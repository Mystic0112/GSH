# GSH Mobile para Android

## Abrir o projeto

Abra `mobile/android` no Android Studio (Giraffe ou mais recente) e aguarde a sincronização Gradle. O app usa minSdk 26 e compile/targetSdk 35.

Se o wrapper ainda não existir, gere-o na pasta `mobile/android` com `gradle wrapper`. O projeto usa o repositório fake por padrão e funciona sem bindings Rust.

## Bindings Rust

Com `crates/mobile-core` pronto e o NDK/SDK Android instalado, execute `mobile/scripts/build-android.sh` na raiz do worktree. O script gera as bindings UniFFI em `mobile/android/app/src/main/java/uniffi`; não edite os arquivos gerados manualmente. Depois conecte `UniffiGshRepository` à API `MobileClient` descrita em `crates/mobile-core/src/lib.rs`.

## Firebase Cloud Messaging

Para notificações push, coloque o `google-services.json` fornecido pelo projeto Firebase em `mobile/android/app/google-services.json`. O serviço FCM e o canal de notificações já estão declarados; falta aplicar o plugin Google Services quando as credenciais do projeto forem disponibilizadas.

## Dados de demonstração

O `GshApplication` injeta `FakeGshRepository`, com workspaces, agentes, pedidos, mensagens Markdown e frames de navegador de exemplo. Troque para `UniffiGshRepository` quando a API nativa estiver definida.
