# gsh-server

O servidor mantém as sessões de terminal no host. Unix usa socket local em
`~/.gsh/gsh-server.sock`; Windows escuta somente em `127.0.0.1` numa porta
efêmera e anuncia porta e token de 32 bytes em
`%USERPROFILE%\.gsh\gsh-server.sock` (arquivo JSON rendezvous). Clientes TCP
devem enviar o campo `tok` no primeiro `hello` do protocolo.

## Início automático no Windows

Execute no terminal do usuário que deve hospedar as sessões:

```powershell
gsh-server install-autostart
gsh-server uninstall-autostart
```

O primeiro comando cria uma tarefa agendada para iniciar no logon desse
usuário; o segundo remove a tarefa. O executável precisa permanecer no mesmo
caminho depois da instalação. O servidor também aceita `--exit-on-idle N` e
`--idle-keeps-sessions`, opções usadas pelo cliente para controlar a saída
ociosa do sidecar.

## Início automático no Linux (systemd --user)

Salve como `~/.config/systemd/user/gsh-server.service`:

```ini
[Unit]
Description=GSH terminal server

[Service]
ExecStart=%h/.local/bin/gsh-server
Restart=on-failure

[Install]
WantedBy=default.target
```

Ative com `systemctl --user enable --now gsh-server.service`. Para permitir o
início sem sessão interativa, habilite o linger do usuário com
`loginctl enable-linger "$USER"`.

## Início automático no macOS (launchd)

Salve `~/Library/LaunchAgents/com.gsh.server.plist`, ajustando o caminho do
binário:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>com.gsh.server</string>
  <key>ProgramArguments</key><array><string>/Users/USER/.local/bin/gsh-server</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
</dict></plist>
```

Carregue com `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.gsh.server.plist`
e remova com `launchctl bootout gui/$(id -u)/com.gsh.server`.
