# GSH Mobile para iOS

Aplicativo SwiftUI (iOS 17+) com `GshKit` como pacote Swift. Sem os artefatos Rust, o app usa `FakeGshRepository` para explorar as telas; com `GshCoreFFI` linkado, o target usa `UniffiGshRepository` e guarda a identidade de pareamento no Keychain. Bindings e XCFramework são artefatos gerados, nunca editados manualmente.

## Abrir no Xcode

Pré-requisitos: Xcode 16 ou posterior e XcodeGen instalado (`brew install xcodegen`). Na raiz do checkout:

```sh
cd mobile/ios
xcodegen generate
open GshMobile.xcodeproj
```

O target de testes inclui testes Swift Testing do `GshKit`. O projeto de saída é gerado por XcodeGen e não deve ser versionado como fonte.

## Core Rust e UniFFI

O core e `mobile/scripts/build-ios.sh` já definem a geração do XCFramework e bindings Swift. Depois de gerar o projeto para o modo Fake, gere os artefatos e regenere o projeto para incluir as fontes e framework opcionais:

```sh
cd ../..
./mobile/scripts/build-ios.sh
cd mobile/ios
xcodegen generate
```

O fluxo gera `mobile/ios/GshCore.xcframework` e `mobile/ios/Sources/GshCoreFFI/GshCore.swift`. O XcodeGen adiciona os dois quando estiverem presentes. O adaptador iOS mapeia `MobileClient`, snapshots, pedidos, mensagens e quadros; o armazenamento de identidade usa Keychain.

## Câmera e pareamento

O scanner usa VisionKit `DataScannerViewController`; câmera indisponível deixa o campo para colar código utilizável. XcodeGen define a descrição de uso da câmera no Info.plist. Para testar, permita câmera no dispositivo e gere um QR de pareamento válido pelo host GSH.

## Push e APNs

1. No Apple Developer, habilite Push Notifications para `com.gorila.gsh.mobile` e crie uma APNs Authentication Key (`.p8`), guardando Key ID e Team ID no gerenciador de segredos do serviço de push.
2. Não adicione a chave `.p8` ao repositório nem ao app. Configure a capability **Push Notifications** no App ID e no perfil de assinatura; o entitlement local inicia em `development` e o perfil de produção deve assinar como `production`.
3. A tela de notificações pede autorização em runtime e registra o dispositivo via APNs. O backend precisa associar o token ao aparelho pareado e enviar `category: GSH_REQUEST`, `requestID` e `kind` (`permission`, `question` ou `plan`) para os atalhos Aprovar/Negar e deep links `gsh://permission/<id>`, `gsh://question/<id>` ou `gsh://plan/<id>` funcionarem de ponta a ponta.

## Aparência e fontes

O tema dark/light espelha `GshPalette` de `crates/app/src/theme.rs`; Hanken Grotesk é a fonte de interface, Montserrat de títulos e JetBrains Mono para comandos e código. Os arquivos TTF incluem suas licenças OFL. SF Symbols são usados para estado e navegação. Controles interativos têm altura mínima de 44 pt e os textos usam estilos relativos para Dynamic Type.

O iOS 26 usa Liquid Glass em cartões com fallback de material translúcido nas versões anteriores. O scanner real e o recebimento de push precisam de aparelho/perfil configurado para validação. O backend ainda precisa receber e associar o token APNs; esta base pede autorização e captura o token.
