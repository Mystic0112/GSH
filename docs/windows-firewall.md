# Firewall do Windows

No primeiro uso de um recurso que aceita conexões da rede, o Firewall do Windows pode pedir permissão para o executável. Isso depende das regras e notificações do Windows. Se precisar do recurso, permita o acesso somente em redes **privadas e confiáveis**; não precisa permitir em redes públicas. Não é necessário desativar o firewall.

| Recurso | Escuta | Quando inicia |
| --- | --- | --- |
| LocalSend | UDP `224.0.0.167:53317` (descoberta multicast) e TCP `53317` (HTTPS) | Ao abrir o pop-up, ao ativar a disponibilidade permanente (`[localsend].alwaysOn`, desligada por padrão) ou temporariamente quando um comando de agente precisa descobrir dispositivos sem servidor ativo. Ao fechar o pop-up, aguarda 20 s e o fim das transferências e solicitações pendentes, salvo se a disponibilidade permanente estiver ligada. |
| Fazenda do Time | UDP `239.255.71.83:47183` (multicast) e TCP em porta dinâmica (correio com senha de time) | Só quando `[farm.team].enabled` está ligado, há nome de time, a rede configurada permite e existe uma aba Fazenda aberta. Fecha ao remover a última aba ou desativar o Time. O padrão segue o Flutter: desligado. No Windows, verificar uma faixa configurada pode usar um socket UDP efêmero antes da escuta. |
| GSH Link | Endpoint de rede Iroh | Apenas no CLI. `gsh link serve` hospeda no Linux; no Windows retorna não suportado antes do bind. `gsh link connect` abre seu próprio endpoint Iroh sob demanda e um proxy TCP local em `127.0.0.1`. `pair`, `devices` e `revoke` não abrem o endpoint. |
| Mobile Hub | Nenhuma | Este worktree não contém um runtime Mobile Hub nem uma configuração `[mobile].enabled`. |

O IPC de status do app (inicialização), o snapshot da ilha (com a sobreposição), o transporte local do `gsh-server` (ao iniciar o servidor), o daemon e os controles do navegador (ao usar o navegador), os túneis/SOCKS de banco (ao conectar por SSH) e a telemetria OTLP/proxy (ao iniciar os respectivos serviços) usam `127.0.0.1` no Windows quando escutam em TCP. São pontos locais, não serviços disponíveis na LAN. Nenhum desses binds foi alterado.
