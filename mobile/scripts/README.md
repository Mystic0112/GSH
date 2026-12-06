# Compilar o núcleo Rust dos apps móveis

Execute os scripts na máquina de build do app. Os scripts usam o gerador
UniFFI do próprio crate (mesma versão da biblioteca) e respeitam
`CARGO_TARGET_DIR`. Não versionar as bibliotecas ou os bindings gerados.
O gate do integrador deve atualizar o `Cargo.lock` antes de usá-lo com `--locked`.

## Android

Instale o NDK pelo SDK Manager, configure `ANDROID_NDK_HOME` e instale:

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk --locked
bash mobile/scripts/build-android.sh
```

O script usa API 26 e coloca as bibliotecas em `mobile/android/app/src/main/jniLibs/`
e o pacote `uniffi.gsh_mobile_core` sob `mobile/android/app/src/main/java/uniffi/`.
O app precisa do JNA para Android para usar os bindings Kotlin gerados.

## iOS

Em um Mac com Xcode selecionado por `xcode-select` e os SDKs instalados:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
bash mobile/scripts/build-ios.sh
```

O script gera `mobile/ios/GshCore.xcframework` com uma fatia para iPhone e uma
universal para simulador, incluindo o módulo C `GshCoreFFI`. O wrapper Swift
fica em `mobile/ios/Sources/GshCoreFFI/` e deve ser compilado em um módulo
Swift com nome distinto de `GshCoreFFI` (por exemplo, `GshCore`).

## Ciclo de vida do cliente

- Implemente `SecureStore` com Keychain ou armazenamento cifrado por chave
  do Android Keystore. O blob identifica o aparelho e contém sua chave privada.
- Use `parsePairingQr` para examinar o ticket e `pair` para parear; use `connect`
  para reutilizar o vínculo salvo. A conexão iroh usa endereços diretos do QR
  quando disponíveis e pode recorrer à descoberta e aos relays.
- Encaminhe `StateListener` à thread principal antes de atualizar a UI. O
  snapshot é a fonte de estado; notificações transitórias podem ser descartadas
  sob carga, e quadros intermediários são substituídos pelo mais recente.
  Evite que o listener mantenha uma referência forte ao `MobileClient`.
- Comandos aceitos entram em fila; isso não confirma execução no host. Não há
  replay de decisões ou mensagens na reconexão, apenas das assinaturas de frames.
- `unpair` desconecta e apaga a credencial local. Para remover também a entrada
  do registro do host, execute `gsh link revoke <id-do-aparelho>` no desktop.
