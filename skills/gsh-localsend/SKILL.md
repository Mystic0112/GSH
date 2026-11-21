# GSH LocalSend

Use `gsh localsend peers [--json] [--wait <seconds>]` to discover nearby LocalSend devices. Use `gsh localsend send <alias|ip> <file...> [--timeout <seconds>]` to request a file transfer through the running GSH app.

Every agent initiated send requires human approval in GSH. Wait for the command result before continuing. A denial or timeout is final: never retry to get around a refusal, and never send secrets, credentials, private keys, or environment files.

If GSH is not running, report that clearly. Do not launch the external LocalSend application or attempt to run LocalSend networking directly from the CLI.
