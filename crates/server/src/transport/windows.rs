use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    mem::size_of,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr::null_mut,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Security::{
        AddAccessAllowedAce, GetTokenInformation, InitializeAcl, InitializeSecurityDescriptor,
        SetSecurityDescriptorControl, SetSecurityDescriptorDacl, SetSecurityDescriptorOwner,
        TokenUser, ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR,
        SECURITY_MAX_SID_SIZE, SE_DACL_PROTECTED, TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        CreateFileW, GetVolumeInformationByHandleW, MoveFileW, CREATE_NEW, FILE_ALL_ACCESS,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    },
    System::{
        SystemServices::{FILE_PERSISTENT_ACLS, SECURITY_DESCRIPTOR_REVISION},
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

use super::{
    authenticate_with_timeout, encode_hex, rendezvous_from_slice, Listener, LocalConnection,
    LocalStream, Rendezvous,
};

const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

pub(super) fn bind(path: &Path) -> io::Result<Listener> {
    let filename = path
        .file_name()
        .filter(|_| path.is_absolute())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "rendezvous path must name an absolute file",
            )
        })?;
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "rendezvous parent is missing")
    })?;
    fs::create_dir_all(parent)?;
    let mut lock_name = filename.to_os_string();
    lock_name.push(".lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(parent.join(lock_name))
        .map_err(|error| {
            if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                already_running()
            } else {
                error
            }
        })?;
    if !regular_file(&lock.metadata()?) {
        return Err(occupied());
    }
    let replace_stale = match fs::symlink_metadata(path) {
        Ok(metadata) if regular_file(&metadata) => {
            let old = read_entry(path)?;
            if connect_entry(old, Some(PROBE_TIMEOUT))
                .and_then(|connection| authenticate_with_timeout(connection, PROBE_TIMEOUT))
                .is_ok()
            {
                return Err(already_running());
            }
            true
        }
        Ok(_) => return Err(occupied()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };

    let inner = TcpListener::bind(loopback(0))?;
    inner.set_nonblocking(true)?;
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let token = encode_hex(&random);
    let encoded = serde_json::to_vec(&Rendezvous {
        v: 1,
        port: inner.local_addr()?.port(),
        token: token.clone(),
    })
    .map_err(io::Error::other)?;
    let temporary = parent.join(format!(".gsh-rendezvous-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = create_private_file(&temporary)?;
    let written = file.write_all(&encoded).and_then(|()| file.sync_all());
    drop(file);
    let published = written.and_then(|()| {
        if replace_stale {
            fs::rename(&temporary, path)
        } else {
            move_new_file(&temporary, path)
        }
    });
    if let Err(error) = published {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(Listener {
        inner,
        path: path.to_owned(),
        _lock: lock,
        token,
    })
}

pub(super) fn connect(path: &Path) -> io::Result<LocalConnection> {
    connect_entry(read_entry(path)?, None)
}

pub(super) fn read_entry(path: &Path) -> io::Result<Rendezvous> {
    const MAX_ENTRY_BYTES: u64 = 1024;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if !regular_file(&file.metadata()?) {
        return Err(occupied());
    }
    let mut bytes = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ENTRY_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    rendezvous_from_slice(&bytes)
}

fn connect_entry(entry: Rendezvous, timeout: Option<Duration>) -> io::Result<LocalConnection> {
    let address = loopback(entry.port);
    let stream = match timeout {
        Some(timeout) => TcpStream::connect_timeout(&address, timeout)?,
        None => TcpStream::connect(address)?,
    };
    Ok(LocalConnection {
        stream: LocalStream::Tcp(stream),
        token: Some(entry.token),
    })
}

fn loopback(port: u16) -> SocketAddr {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port).into()
}

fn regular_file(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

fn already_running() -> io::Error {
    io::Error::new(io::ErrorKind::AddrInUse, "gsh-server is already running")
}

fn occupied() -> io::Error {
    io::Error::new(io::ErrorKind::AddrInUse, "rendezvous path is occupied")
}

#[repr(C)]
#[derive(Default)]
struct TokenUserBuffer {
    user: TOKEN_USER,
    sid: [u32; SECURITY_MAX_SID_SIZE as usize / size_of::<u32>()],
}

#[repr(C)]
#[derive(Default)]
struct OwnerAcl {
    acl: ACL,
    ace: ACCESS_ALLOWED_ACE,
    sid: [u32; SECURITY_MAX_SID_SIZE as usize / size_of::<u32>()],
}

fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path contains NUL",
        ));
    }
    wide.push(0);
    Ok(wide)
}

fn move_new_file(source: &Path, destination: &Path) -> io::Result<()> {
    let source = wide_path(source)?;
    let destination = wide_path(destination)?;
    // SAFETY: both buffers are live NUL-terminated paths.
    if unsafe { MoveFileW(source.as_ptr(), destination.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn create_private_file(path: &Path) -> io::Result<File> {
    let wide = wide_path(path)?;
    let mut token = null_mut();
    let mut user = TokenUserBuffer::default();
    let mut returned = 0;
    let mut acl = OwnerAcl::default();
    let acl_ptr = (&mut acl as *mut OwnerAcl).cast::<ACL>();
    let mut descriptor = SECURITY_DESCRIPTOR::default();
    let descriptor_ptr = (&mut descriptor as *mut SECURITY_DESCRIPTOR).cast();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor_ptr,
        bInheritHandle: 0,
    };
    // SAFETY: the token handle and aligned Win32 buffers live through CreateFileW;
    // the descriptor and ACL borrow those buffers only for the synchronous call.
    let file = unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let _token = OwnedHandle::from_raw_handle(token);
        if GetTokenInformation(
            token,
            TokenUser,
            (&mut user as *mut TokenUserBuffer).cast(),
            size_of::<TokenUserBuffer>() as u32,
            &mut returned,
        ) == 0
            || InitializeAcl(acl_ptr, size_of::<OwnerAcl>() as u32, ACL_REVISION) == 0
            || AddAccessAllowedAce(acl_ptr, ACL_REVISION, FILE_ALL_ACCESS, user.user.User.Sid) == 0
            || InitializeSecurityDescriptor(descriptor_ptr, SECURITY_DESCRIPTOR_REVISION) == 0
            || SetSecurityDescriptorOwner(descriptor_ptr, user.user.User.Sid, 0) == 0
            || SetSecurityDescriptorDacl(descriptor_ptr, 1, acl_ptr, 0) == 0
            || SetSecurityDescriptorControl(descriptor_ptr, SE_DACL_PROTECTED, SE_DACL_PROTECTED)
                == 0
        {
            return Err(io::Error::last_os_error());
        }
        let handle = CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            &attributes,
            CREATE_NEW,
            FILE_FLAG_OPEN_REPARSE_POINT,
            null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let file = File::from_raw_handle(handle);
        let mut flags = 0;
        let checked = GetVolumeInformationByHandleW(
            handle,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        );
        if checked == 0 || flags & FILE_PERSISTENT_ACLS == 0 {
            let error = if checked == 0 {
                io::Error::last_os_error()
            } else {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "rendezvous volume does not support ACLs",
                )
            };
            drop(file);
            let _ = fs::remove_file(path);
            return Err(error);
        }
        file
    };
    Ok(file)
}

#[cfg(all(test, not(gsh_ipc_embeds_transport)))]
mod tests {
    use super::*;
    use std::{sync::atomic::AtomicBool, thread, time::Instant};
    use windows_sys::Win32::Security::{
        EqualSid, GetAce, GetFileSecurityW, GetSecurityDescriptorControl,
        GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, DACL_SECURITY_INFORMATION,
        OWNER_SECURITY_INFORMATION,
    };

    #[test]
    fn published_file_grants_access_to_its_owner_only() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.sock");
        let _listener = bind(&path).unwrap();
        let path = wide_path(&path).unwrap();
        let mut buffer = [0u32; 128];
        let descriptor = buffer.as_mut_ptr().cast();
        let mut required = 0;
        let mut control = 0;
        let mut revision = 0;
        let mut present = 0;
        let mut defaulted = 0;
        let mut owner = null_mut();
        let mut acl = null_mut();
        let mut ace = null_mut();
        // SAFETY: the path and the descriptor's backing storage stay alive
        // while the descriptor and the pointers into it are inspected.
        unsafe {
            assert_ne!(
                GetFileSecurityW(
                    path.as_ptr(),
                    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                    descriptor,
                    size_of::<[u32; 128]>() as u32,
                    &mut required,
                ),
                0
            );
            assert_ne!(
                GetSecurityDescriptorControl(descriptor, &mut control, &mut revision),
                0
            );
            assert_ne!(control & SE_DACL_PROTECTED, 0);
            assert_ne!(
                GetSecurityDescriptorOwner(descriptor, &mut owner, &mut defaulted),
                0
            );
            assert!(!owner.is_null());
            assert_ne!(
                GetSecurityDescriptorDacl(descriptor, &mut present, &mut acl, &mut defaulted),
                0
            );
            assert_ne!(present, 0);
            assert!(!acl.is_null());
            assert_eq!((*acl).AceCount, 1);
            assert_ne!(GetAce(acl, 0, &mut ace), 0);
            let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
            assert_eq!((*ace).Header.AceType, 0);
            assert_eq!((*ace).Header.AceFlags, 0);
            assert_ne!(EqualSid(owner, (&raw mut (*ace).SidStart).cast()), 0);
        }
    }

    #[test]
    fn replaces_stale_token_even_when_the_old_port_is_listening() {
        let directory = tempfile::tempdir().unwrap();
        let old_path = directory.path().join("old.sock");
        let path = directory.path().join("server.sock");
        let old = bind(&old_path).unwrap();
        let port = old.inner.local_addr().unwrap().port();
        let token = "ab".repeat(32);
        let stale = Rendezvous {
            v: 1,
            port,
            token: token.clone(),
        };
        fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let worker = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            let accepted = loop {
                match old.accept() {
                    Ok(accepted) => break accepted,
                    Err(error)
                        if error.kind() == io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("missing probe: {error}"),
                }
            };
            crate::protocol::connect(
                accepted,
                &crate::server::Sessions::default(),
                &AtomicBool::new(false),
            )
            .unwrap();
        });
        let listener = bind(&path).unwrap();
        worker.join().unwrap();
        let entry = read_entry(&path).unwrap();
        assert_ne!(entry.token, token);
        assert_eq!(entry.port, listener.inner.local_addr().unwrap().port());
    }

    #[test]
    fn replaces_rendezvous_left_without_a_listener() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server.sock");
        let first = bind(&path).unwrap();
        let stale = fs::read(&path).unwrap();
        drop(first);
        fs::write(&path, &stale).unwrap();
        let second = bind(&path).unwrap();
        assert_ne!(fs::read(&path).unwrap(), stale);
        drop(second);
        assert!(!path.exists());
    }
}
