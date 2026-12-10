//! Sessão de mídia do sistema. Os backends publicam somente eventos; a ilha
//! não mantém um relógio/polling próprio para descobrir faixas.

use iced::{stream, Subscription};
#[cfg(any(target_os = "linux", target_os = "windows", test))]
use std::io::Cursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaTrack {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Bytes da capa, quando o player fornece uma miniatura legível.
    pub artwork: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn clean_metadata(value: Option<String>, max_chars: usize) -> String {
    let value = value.unwrap_or_default();
    value
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect()
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn clean_artwork(artwork: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let bytes = artwork?;
    if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes.clone()))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()?;
    Some(bytes)
}

/// Remove faixas vazias e normaliza metadados opcionais dos backends.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
pub fn normalize_track(
    title: Option<String>,
    artist: Option<String>,
    playing: bool,
    artwork: Option<Vec<u8>>,
) -> Option<MediaTrack> {
    let title = clean_metadata(title, 240);
    let artist = clean_metadata(artist, 120);
    if title.is_empty() && artist.is_empty() {
        return None;
    }
    let title = if title.is_empty() {
        artist.clone()
    } else {
        title
    };
    Some(MediaTrack {
        title,
        artist,
        playing,
        artwork: clean_artwork(artwork),
    })
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerSnapshot {
    pub playback: PlaybackState,
    pub has_metadata: bool,
}

/// Escolhe a sessão reproduzindo; na ausência, conserva a primeira pausada
/// que tenha metadados. A ordem recebida do backend desempata de forma estável.
#[cfg(any(target_os = "linux", test))]
pub fn choose_active_player(players: &[PlayerSnapshot]) -> Option<usize> {
    players
        .iter()
        .position(|player| player.playback == PlaybackState::Playing && player.has_metadata)
        .or_else(|| {
            players
                .iter()
                .position(|player| player.playback == PlaybackState::Paused && player.has_metadata)
        })
}

pub fn subscription() -> Subscription<MediaTrackEvent> {
    Subscription::run(|| {
        stream::channel(8, |output| async move {
            backend::listen(output).await;
        })
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaTrackEvent {
    Changed(Option<MediaTrack>),
}

pub async fn command(command: MediaCommand) {
    backend::command(command).await;
}

#[cfg(target_os = "windows")]
mod backend {
    use super::{MediaCommand, MediaTrackEvent};
    use iced::futures::channel::mpsc;

    pub async fn listen(mut output: mpsc::Sender<MediaTrackEvent>) {
        super::windows_backend::listen(&mut output).await;
    }

    pub async fn command(command: MediaCommand) {
        super::windows_backend::command(command).await;
    }
}

#[cfg(target_os = "windows")]
mod windows_backend {
    use super::{normalize_track, MediaCommand, MediaTrack, MediaTrackEvent};
    use iced::futures::{channel::mpsc, SinkExt};
    use tokio::sync::mpsc as tokio_mpsc;
    use windows::Foundation::TypedEventHandler;
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    use windows::Media::Control::{
        CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
        PlaybackInfoChangedEventArgs,
    };
    use windows::Storage::Streams::DataReader;

    async fn current_track(
        session: &GlobalSystemMediaTransportControlsSession,
    ) -> Option<MediaTrack> {
        let properties = session.TryGetMediaPropertiesAsync().ok()?.await.ok()?;
        let title = properties.Title().ok().map(|value| value.to_string());
        let artist = properties.Artist().ok().map(|value| value.to_string());
        let playing = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(|status| {
                status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
            });
        let artwork = read_artwork(&properties).await;
        normalize_track(title, artist, playing, artwork)
    }

    async fn read_artwork(
        properties: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<Vec<u8>> {
        let open = properties.Thumbnail().ok()?.OpenReadAsync().ok()?;
        // WinRT stream interfaces are not Send. Keep them on this side of
        // the load await so the iced subscription can run on its executor.
        let (reader, size) = {
            let stream = open.await.ok()?;
            let size = stream.Size().ok()?;
            if size == 0 || size > 2 * 1024 * 1024 {
                return None;
            }
            let input = stream.GetInputStreamAt(0).ok()?;
            (DataReader::CreateDataReader(&input).ok()?, size)
        };
        reader.LoadAsync(size as u32).ok()?.await.ok()?;
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        Some(bytes)
    }

    pub async fn listen(output: &mut mpsc::Sender<MediaTrackEvent>) {
        let Ok(operation) = Manager::RequestAsync() else {
            return;
        };
        let Ok(manager) = operation.await else { return };
        let (wake_tx, mut wake_rx) = tokio_mpsc::unbounded_channel::<()>();
        let manager_wake = wake_tx.clone();
        let Ok(manager_token) = manager.CurrentSessionChanged(&TypedEventHandler::<
            GlobalSystemMediaTransportControlsSessionManager,
            CurrentSessionChangedEventArgs,
        >::new(move |_, _| {
            let _ = manager_wake.send(());
            Ok(())
        })) else {
            return;
        };

        let mut last: Option<MediaTrack> = None;
        loop {
            let session = manager.GetCurrentSession().ok();
            if let Some(session) = session.as_ref() {
                let properties_wake = wake_tx.clone();
                let playback_wake = wake_tx.clone();
                let Ok(properties_token) =
                    session.MediaPropertiesChanged(&TypedEventHandler::<
                        GlobalSystemMediaTransportControlsSession,
                        MediaPropertiesChangedEventArgs,
                    >::new(move |_, _| {
                        let _ = properties_wake.send(());
                        Ok(())
                    }))
                else {
                    break;
                };
                let Ok(playback_token) =
                    session.PlaybackInfoChanged(&TypedEventHandler::<
                        GlobalSystemMediaTransportControlsSession,
                        PlaybackInfoChangedEventArgs,
                    >::new(move |_, _| {
                        let _ = playback_wake.send(());
                        Ok(())
                    }))
                else {
                    let _ = session.RemoveMediaPropertiesChanged(properties_token);
                    break;
                };
                let next = current_track(session).await;
                if next != last {
                    last = next.clone();
                    if output.send(MediaTrackEvent::Changed(next)).await.is_err() {
                        break;
                    }
                }
                let _ = wake_rx.recv().await;
                let _ = session.RemoveMediaPropertiesChanged(properties_token);
                let _ = session.RemovePlaybackInfoChanged(playback_token);
            } else {
                if last.take().is_some()
                    && output.send(MediaTrackEvent::Changed(None)).await.is_err()
                {
                    break;
                }
                let _ = wake_rx.recv().await;
            }
        }
        let _ = manager.RemoveCurrentSessionChanged(manager_token);
    }

    pub async fn command(command: MediaCommand) {
        let Ok(operation) = Manager::RequestAsync() else {
            return;
        };
        let Ok(manager) = operation.await else { return };
        let Ok(session) = manager.GetCurrentSession() else {
            return;
        };
        let operation = match command {
            MediaCommand::PlayPause => session.TryTogglePlayPauseAsync(),
            MediaCommand::Next => session.TrySkipNextAsync(),
            MediaCommand::Previous => session.TrySkipPreviousAsync(),
        };
        if let Ok(operation) = operation {
            let _ = operation.await;
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_backend {
    use super::{
        choose_active_player, normalize_track, MediaCommand, MediaTrack, MediaTrackEvent,
        PlaybackState, PlayerSnapshot,
    };
    use iced::futures::{channel::mpsc, SinkExt, StreamExt};
    use std::collections::{HashMap, HashSet};
    use tokio::sync::mpsc as tokio_mpsc;
    use zbus::OwnedVariant;
    use zbus::{fdo::DBusProxy, Connection, Proxy};

    const PLAYER_PREFIX: &str = "org.mpris.MediaPlayer2.";
    const ROOT: &str = "/org/mpris/MediaPlayer2";
    const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

    struct SessionSnapshot {
        name: String,
        state: PlayerSnapshot,
        track: Option<MediaTrack>,
    }

    async fn sessions(connection: &Connection) -> Vec<SessionSnapshot> {
        let Ok(bus) = DBusProxy::new(connection).await else {
            return Vec::new();
        };
        let Ok(names) = bus.list_names().await else {
            return Vec::new();
        };
        let mut result = Vec::new();
        for name in names {
            let name = name.to_string();
            if !name.starts_with(PLAYER_PREFIX) {
                continue;
            }
            let Ok(proxy) = Proxy::new(connection, name.as_str(), ROOT, PLAYER_IFACE).await else {
                continue;
            };
            let status = proxy.get_property::<String>("PlaybackStatus").await.ok();
            let playback = match status.as_deref() {
                Some("Playing") => PlaybackState::Playing,
                Some("Paused") => PlaybackState::Paused,
                _ => PlaybackState::Stopped,
            };
            let playing = playback == PlaybackState::Playing;
            let metadata = proxy
                .get_property::<HashMap<String, OwnedVariant>>("Metadata")
                .await
                .ok();
            let title = metadata
                .as_ref()
                .and_then(|values| values.get("xesam:title"))
                .and_then(|value| String::try_from(value.try_clone().ok()?).ok());
            let artist = metadata
                .as_ref()
                .and_then(|values| values.get("xesam:artist"))
                .and_then(|value| Vec::<String>::try_from(value.try_clone().ok()?).ok())
                .and_then(|values| values.into_iter().next());
            let artwork = metadata
                .as_ref()
                .and_then(|values| values.get("mpris:artUrl"))
                .and_then(|value| String::try_from(value.try_clone().ok()?).ok());
            let track =
                normalize_track(title, artist, playing, read_cover(artwork.as_deref()).await);
            result.push(SessionSnapshot {
                name,
                state: PlayerSnapshot {
                    playback,
                    has_metadata: track.is_some(),
                },
                track,
            });
        }
        result
    }

    async fn read_cover(uri: Option<&str>) -> Option<Vec<u8>> {
        use tokio::io::AsyncReadExt;

        let path = uri?.strip_prefix("file://")?;
        if path.contains('%') {
            return None;
        }
        let metadata = tokio::fs::metadata(path).await.ok()?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 2 * 1024 * 1024 {
            return None;
        }
        let file = tokio::fs::File::open(path).await.ok()?;
        let mut bytes = Vec::new();
        file.take(2 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .await
            .ok()?;
        if bytes.len() > 2 * 1024 * 1024 {
            return None;
        }
        Some(bytes)
    }

    async fn active(connection: &Connection) -> Option<(String, MediaTrack)> {
        let players = sessions(connection).await;
        let snapshots = players
            .iter()
            .map(|session| session.state)
            .collect::<Vec<_>>();
        let index = choose_active_player(&snapshots)?;
        let selected = players.into_iter().nth(index)?;
        Some((selected.name, selected.track?))
    }

    async fn watch_name(
        connection: Connection,
        name: String,
        wake: tokio_mpsc::UnboundedSender<()>,
    ) {
        let Ok(proxy) = Proxy::new_owned(connection, name, ROOT, PLAYER_IFACE).await else {
            return;
        };
        let Ok(mut signals) = proxy.receive_signal("PropertiesChanged").await else {
            return;
        };
        while signals.next().await.is_some() {
            if wake.send(()).is_err() {
                break;
            }
        }
    }

    async fn watch_bus_names(connection: Connection, wake: tokio_mpsc::UnboundedSender<()>) {
        let Ok(proxy) = Proxy::new(
            &connection,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .await
        else {
            return;
        };
        let Ok(mut signals) = proxy.receive_signal("NameOwnerChanged").await else {
            return;
        };
        while signals.next().await.is_some() {
            if wake.send(()).is_err() {
                break;
            }
        }
    }

    pub async fn listen(output: &mut mpsc::Sender<MediaTrackEvent>) {
        let Ok(connection) = Connection::session().await else {
            return;
        };
        let (wake_tx, mut wake_rx) = tokio_mpsc::unbounded_channel();
        tokio::spawn(watch_bus_names(connection.clone(), wake_tx.clone()));
        let mut watched = HashSet::new();
        let mut previous: Option<MediaTrack> = None;
        loop {
            let current = sessions(&connection).await;
            for player in &current {
                if watched.insert(player.name.clone()) {
                    tokio::spawn(watch_name(
                        connection.clone(),
                        player.name.clone(),
                        wake_tx.clone(),
                    ));
                }
            }
            let snapshots = current
                .iter()
                .map(|session| session.state)
                .collect::<Vec<_>>();
            let selected =
                choose_active_player(&snapshots).and_then(|index| current.into_iter().nth(index));
            let track = selected.and_then(|session| session.track);
            if track != previous {
                previous = track.clone();
                if output.send(MediaTrackEvent::Changed(track)).await.is_err() {
                    break;
                }
            }
            if wake_rx.recv().await.is_none() {
                break;
            }
        }
    }

    pub async fn command(command: MediaCommand) {
        let Ok(connection) = Connection::session().await else {
            return;
        };
        let Some((name, _)) = active(&connection).await else {
            return;
        };
        let Ok(proxy) = Proxy::new(&connection, name.as_str(), ROOT, PLAYER_IFACE).await else {
            return;
        };
        let method = match command {
            MediaCommand::PlayPause => "PlayPause",
            MediaCommand::Next => "Next",
            MediaCommand::Previous => "Previous",
        };
        let _ = proxy.call_method(method, &()).await;
    }
}

#[cfg(target_os = "linux")]
mod backend {
    use super::{MediaCommand, MediaTrackEvent};
    use iced::futures::channel::mpsc;

    pub async fn listen(mut output: mpsc::Sender<MediaTrackEvent>) {
        super::linux_backend::listen(&mut output).await;
    }

    pub async fn command(command: MediaCommand) {
        super::linux_backend::command(command).await;
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod backend {
    use super::MediaCommand;
    use iced::futures::channel::mpsc;

    // macOS: MediaRemote é privada; manter este backend sem suporte até existir
    // uma API pública do sistema que preserve compatibilidade.
    pub async fn listen(_output: mpsc::Sender<super::MediaTrackEvent>) {
        std::future::pending::<()>().await;
    }

    pub async fn command(_command: MediaCommand) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_metadata_means_no_chip() {
        assert_eq!(normalize_track(None, None, false, None), None);
        assert_eq!(
            normalize_track(Some(" ".into()), Some("".into()), false, None),
            None
        );
    }

    #[test]
    fn missing_title_uses_artist_and_empty_artwork_is_discarded() {
        let track = normalize_track(None, Some(" Artista ".into()), true, Some(Vec::new()));
        assert_eq!(
            track,
            Some(MediaTrack {
                title: "Artista".into(),
                artist: "Artista".into(),
                playing: true,
                artwork: None,
            })
        );
    }

    #[test]
    fn active_player_prefers_playing_then_paused_metadata() {
        let players = [
            PlayerSnapshot {
                playback: PlaybackState::Paused,
                has_metadata: true,
            },
            PlayerSnapshot {
                playback: PlaybackState::Playing,
                has_metadata: false,
            },
            PlayerSnapshot {
                playback: PlaybackState::Playing,
                has_metadata: true,
            },
        ];
        assert_eq!(choose_active_player(&players), Some(2));
        assert_eq!(choose_active_player(&players[..1]), Some(0));
        assert_eq!(choose_active_player(&players[1..2]), None);
        assert_eq!(
            choose_active_player(&[PlayerSnapshot {
                playback: PlaybackState::Stopped,
                has_metadata: true
            }]),
            None
        );
    }
}
