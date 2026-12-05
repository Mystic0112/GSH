# Releases

## Publicar uma versão

1. Confirme as mudanças e crie a tag anotada: `git tag -a vX.Y.Z -m "GSH vX.Y.Z"`.
2. Envie a tag: `git push origin vX.Y.Z`.
3. Os workflows `Release Linux` e `Release Windows` executam em paralelo e publicam
   os arquivos na mesma GitHub Release intitulada `GSH vX.Y.Z`. Se ela ainda não
   existir, o primeiro workflow a chegar a cria; o outro reutiliza a release.

Também é possível executar qualquer workflow manualmente. Informe `tag_name` com
uma tag existente, por exemplo `v1.2.3`.

## Arquivos publicados

- Linux (`ubuntu-latest`): `gsh-linux-x86_64.tar.gz`, com `gsh-app`, `gsh`,
  `gsh-server`, `README.txt` e `LICENSE`.
- Windows (`windows-latest`): `gsh-windows-x86_64.zip`, com `gsh-app.exe`,
  `gsh.exe`, `gsh-server.exe`, `README.txt` e `LICENSE`.
- Cada plataforma publica um arquivo de checksum próprio:
  `SHA256SUMS-linux-x86_64` e `SHA256SUMS-windows-x86_64`. Os workflows também
  guardam uma cópia dos arquivos como artifacts por 30 dias.

O branding atual só fornece `crates/app/assets/branding/gsh_logo.png`. Como não
há um recurso `.ico` nem dependência de recursos Windows no projeto, o executável
Windows ainda não incorpora um ícone personalizado. Para embuti-lo será necessário
adicionar um recurso `.ico` e uma dependência/ferramenta de build; isso fica fora
desta release.

## Instalação

### Windows

Baixe `gsh-windows-x86_64.zip` e `SHA256SUMS-windows-x86_64` da mesma release. No PowerShell, na
pasta dos downloads, confira o arquivo com
`(Get-FileHash .\gsh-windows-x86_64.zip -Algorithm SHA256).Hash` e compare o
resultado com a linha de `SHA256SUMS-windows-x86_64`. Extraia o ZIP e execute `gsh-app.exe`.
Mantenha os três executáveis juntos; `gsh.exe` e `gsh-server.exe` são usados como
CLI e servidor remoto.

### Linux

Baixe `gsh-linux-x86_64.tar.gz` e `SHA256SUMS-linux-x86_64` da mesma release.
Confira com `sha256sum -c SHA256SUMS-linux-x86_64`, extraia com `tar -xzf gsh-linux-x86_64.tar.gz` e
execute `./gsh-app`. Mantenha os três binários juntos.

## Checklist de validação manual

- Confirme que a release da tag tem os dois pacotes e os dois arquivos de checksum.
- Confira os hashes em Windows e Linux e extraia cada pacote sem erros.
- Abra `gsh-app.exe` no Windows e `gsh-app` no Linux; confirme que a janela abre
  sem console extra no Windows.
- Confirme a disponibilidade de `gsh`/`gsh.exe` e inicie `gsh-server`/
  `gsh-server.exe` em um host de teste.
- Confirme que `README.txt` e `LICENSE` estão incluídos em cada pacote.
- Observe que o executável Windows ainda usa o ícone padrão do sistema.
