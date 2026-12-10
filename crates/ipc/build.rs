// transport/windows.rs do gsh-server é incluído aqui via #[path]; os testes dele
// dependem de crate::protocol do server e só rodam lá.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(gsh_ipc_embeds_transport)");
    println!("cargo::rustc-cfg=gsh_ipc_embeds_transport");
}
