# Hypinus

Chat de equipes open source, somente self-host. Cliente desktop em Rust com GPUI, servidor em Rust com PostgreSQL.

Estado: início do projeto. Servidor testado com PostgreSQL e Alarik; **o cliente ainda não foi revisado de ponta a ponta**. Há código para conversa, fórum e Kanban, anexos e mensagens de voz, reações, comunicados, webhooks e auditoria. Veja [TODO.md](TODO.md).

## Como funciona

Pense num Discord privado, no modelo do TeamSpeak: **o aplicativo é público, o servidor é de quem hospeda**. O app não traz servidor nem conteúdo, ele só se conecta ao endereço que você informar. Não há cadastro aberto nem lista pública de comunidades.

1. Alguém hospeda o servidor (veja [Instalação em um servidor](#instalação-em-um-servidor-dokploy)). No primeiro início, o log mostra o convite do Dono, que cria a conta e a org.
2. O Dono ou um Administrador copia um convite e envia a você, junto com o endereço do servidor.
3. No app, clique em **Tenho um convite**, informe o **Servidor**, o convite, um usuário e uma senha. A conta passa a existir naquele servidor.
4. Você pode entrar em outros servidores do mesmo jeito. Cada um fica salvo no app, com a própria sessão, e **Trocar de servidor** (em **Minha conta**) alterna entre eles. Um fica conectado por vez.

As contas são independentes: a de um servidor não vale em outro, e os dados ficam só na máquina de quem hospeda.

Em **Minha conta**, **Janela**, a opção **Ir para a bandeja ao fechar** (ligada por padrão) faz o X esconder o app ao lado do relógio. Clique no ícone para abrir. Para sair de verdade, use **Sair** no menu do ícone ou **Fechar o app** na conta.

## Baixar (Windows)

Pegue o `Hypinus-windows-x64.exe` na [última Release](../../releases/latest) e execute. Ele não tem assinatura digital: no aviso do SmartScreen, use **Mais informações** e **Executar assim mesmo**. O arquivo `.sha256` ao lado serve para conferir o download.

Na primeira execução o app se instala para o usuário em `%LOCALAPPDATA%\Programs\Hypinus`, cria atalhos no Menu Iniciar e na área de trabalho e abre a cópia instalada: o arquivo baixado pode ser apagado.

Na tela de entrada, informe no campo **Servidor** o endereço `https://` da sua instalação. O último usado fica lembrado.

Cada push na `main` publica uma versão `v0.1.N`, onde `N` é o número da execução no GitHub Actions. Pull requests não geram release: só rodam o CI. Quando há versão nova, o app mostra **Baixar** na barra de título: baixe, feche o app e execute o arquivo baixado, que atualiza a cópia instalada.

## Estrutura

| Caminho | Conteúdo |
|---|---|
| `crates/protocol` | Tipos e validações compartilhados |
| `crates/server` | Axum, SQLx, PostgreSQL; migrations em `migrations/` |
| `crates/client` | GPUI com gpui-component (via `gpui-kit`) |
| `docs/adr` | Decisões de arquitetura |
| [docs/color-system.md](docs/color-system.md) | Cores do cliente |
| [GLOSSARY.md](GLOSSARY.md) | Vocabulário do domínio |

### Servidor (`crates/server/src`)

| Módulo | Responsabilidade |
|---|---|
| `main.rs` | Estado compartilhado e rotas |
| `auth.rs`, `account.rs` | Sessões, convites, bloqueio de login e senha |
| `companies.rs` | Orgs, servidores, quem participa de cada um |
| `icons.rs` | Fotos dos servidores |
| `calls.rs` | Salas: token do LiveKit, quem está dentro e quem perde o acesso |
| `limit.rs` | Limite por minuto: webhooks e envios de anexo |
| `access.rs` | **Único** lugar que decide quem vê e gerencia o quê |
| `realtime.rs` | WebSocket, presença e destinatários dos eventos |
| `channels.rs`, `chat.rs`, `board.rs`, `files.rs` | Canais, mensagens, tópicos e Kanban, anexos |
| `announcements.rs`, `webhooks.rs`, `audit.rs` | Comunicados, webhooks e auditoria |

### Cliente (`crates/client/src`)

| Caminho | Responsabilidade |
|---|---|
| `state.rs`, `sync.rs` | O que o cliente sabe e como acompanha o servidor |
| `actions/` | O que o usuário faz, por assunto |
| `ui/` | Telas; `widgets.rs` tem o comportamento compartilhado e `theme.rs` as cores |
| `call/` | Dentro de uma sala: sessão, captura de tela, som do computador, vídeo recebido |
| `net.rs`, `media.rs`, `session.rs`, `notify.rs` | HTTP/WebSocket, áudio e arquivos, cofre, notificações |

Para ver as telas sem servidor (apenas em build de desenvolvimento): `HYPINU_DEMO=chat` (ou `forum`, `kanban`, `topic`, `admin`, `account`, `confirm`).

## Requisitos de desenvolvimento (Windows)

- Rust (rustup), Visual Studio Build Tools com C++ e Windows SDK, CMake
- Docker Desktop (usa WSL2)

## Rodando

```powershell
Copy-Item .env.example .env   # preencha todas as senhas e chaves
docker compose up -d db alarik livekit   # sem o container `server`, que ocuparia a porta 3333

cargo run -p hypinu-server    # lê o .env; imprime o convite do primeiro administrador
cargo run -p hypinu-client    # em outro terminal
```

Para recompilar e reabrir sozinho a cada alteração, instale o watchexec uma vez (`cargo install watchexec-cli --locked`) e rode:

```powershell
watchexec -r -w crates/client -w crates/protocol -- cargo run -p hypinu-client
watchexec -r -w crates/server -w crates/protocol -- cargo run -p hypinu-server
```

No VS Code, `Ctrl+Shift+B` roda os dois. No app, `Ctrl+R` fecha e abre de novo, sem recompilar (desligado quando se usa o watch do VS Code).

Para abrir duas contas no mesmo computador, use `$env:HYPINU_PROFILE = "bob"` no segundo terminal.

No cliente, use **Tenho um convite** para criar a conta com usuário, senha e convite. O campo **Servidor** recebe o endereço da instalação. Cada servidor em que você entra fica na lista da tela de entrada, com a própria sessão: o app reabre no último, e **Trocar de servidor** (em **Minha conta**) leva aos outros sem pedir senha. Um fica conectado por vez. A primeira conta é a do Dono, que cria a org. Nos próximos acessos, deixe o convite vazio. O Administrador copia convites em **Configurar servidor**, no menu do nome da org.

## Instalação em um servidor (Dokploy)

Tudo sobe pelo `compose.yaml`; o Traefik do Dokploy faz o HTTPS.

1. Crie um serviço **Docker Compose** apontando para este repositório, com o caminho `compose.yaml` (não inclua o `compose.override.yaml`, que é só para desenvolvimento).
2. Preencha as variáveis de ambiente conforme o `.env.example`, com os endereços de produção:

   ```sh
   S3_PUBLIC_URL=https://arquivos.suaempresa.com.br
   LIVEKIT_PUBLIC_URL=wss://salas.suaempresa.com.br
   LIVEKIT_NODE_IP=<IP público da máquina>
   LIVEKIT_BIND=0.0.0.0
   ```

3. Ative **Isolated Deployments**, para os serviços continuarem se enxergando pela rede interna.
4. Na aba **Domains**, crie três domínios com HTTPS:

   | Domínio | Serviço | Porta do container |
   |---|---|---|
   | chat | `server` | 3333 |
   | arquivos | `alarik` | 8080 |
   | salas | `livekit` | 7880 |

5. Libere no firewall **7881/tcp** e **7882/udp**: áudio e vídeo vão direto ao LiveKit, sem passar pelo Traefik.
6. Faça o deploy. O convite do primeiro administrador aparece nos logs do `server`.

O cliente só aceita `http://` e `ws://` em `127.0.0.1`; fora dele exige `https://` e `wss://`. Este passo a passo ainda não foi ensaiado em um Dokploy real.

## Anexos

Só entram os tipos abaixo, conferidos pela extensão no servidor (o tipo informado pelo app é ignorado), até 100 MB por arquivo:

- imagens: png, jpg, jpeg, gif, webp;
- documentos: pdf, doc, docx, xls, xlsx, ppt, pptx, odt, ods, odp, txt, csv, md;
- compactado: zip (o conteúdo não é inspecionado);
- áudio e vídeo: wav, mp3, ogg, m4a, mp4, webm, mov, mkv.

Programas, scripts, HTML e SVG são recusados. A lista fica em `crates/protocol`. No app, **Baixar** salva na pasta de Downloads (ou na escolhida em **Minha conta**); o clique direito abre as outras opções.

## Webhooks

O Administrador gera a URL na engrenagem de um canal de conversa. Um sistema externo publica assim:

```sh
curl -X POST "$URL_DO_WEBHOOK" -H "Content-Type: application/json" -d '{"text":"build concluído"}'
```

A URL é a credencial. Gerar outra, ou usar **Revogar**, invalida a anterior. Cada webhook aceita 60 mensagens por minuto.

## Foto do servidor

PNG, JPEG, GIF ou WebP de até 2 MB, conferida pelo conteúdo. Exige o Alarik.

## Salas de voz e tela

O servidor de mídia é o LiveKit, já incluído no `compose.yaml` (chaves no `.env`). Dentro de uma sala:

- microfone com cancelamento de eco e redução de ruído, silenciar o microfone ou a sala inteira;
- compartilhar um monitor (com miniatura) ou uma janela em 720p 30, 1080p 30, 1080p 60, 1440p 30 ou 1440p 60 fps, nunca acima do tamanho da própria tela;
- assistir uma transmissão só quando quiser (nada é recebido antes), ver a própria, parar de assistir e usar tela cheia (Esc sai);
- volume da chamada (Windows), o mesmo do app no misturador de volume;
- chamada também nas mensagens diretas, abertas pelo primeiro botão da coluna de servidores;
- som do computador junto (Windows), excluindo o próprio app, para as vozes da sala não voltarem como eco;
- microfone e saída escolhidos em **Minha conta**;
- limite de pessoas opcional, escolhido ao criar a sala (2 a 25);
- sons ao entrar e sair da sala e em mensagem de conversa que não está aberta, desligáveis em **Minha conta**.

Em produção, veja a instalação com Dokploy acima. Não compartilhe um LiveKit entre duas instalações: cada uma expulsaria os participantes da outra.

No Windows o cliente compila com o runtime C estático (`.cargo/config.toml`), exigido pelo WebRTC; a primeira compilação baixa a biblioteca e leva alguns minutos.

## Anexos

Até 100 MB cada, 30 envios por minuto por Membro. Envios que não viram mensagem em um dia são apagados. A imagem do Alarik está fixada por digest no `compose.yaml`.

## Proteção dos dados

Sem criptografia ponta a ponta, por decisão ([ADR 0014](docs/adr/0014-protecao-em-transito-e-em-repouso.md)): quem administra a máquina consegue ler. Para o resto:

- **Em trânsito:** o cliente só aceita `http://` no próprio computador. Em rede, o Traefik faz o HTTPS. O `compose.yaml` não publica banco, Alarik nem servidor na máquina, só as duas portas de mídia do LiveKit.
- **Em repouso:** o Docker não cifra os volumes. Coloque o diretório de dados do Docker em um disco cifrado (LUKS no Linux, BitLocker no Windows).
- **Backup:** sempre cifrado, como abaixo. Guarde a senha e o `.env` fora do servidor: sem a senha o backup não abre.

## Backup

Guarde o dump do PostgreSQL **e** o volume `alarik` (anexos). A restauração completa ainda não foi ensaiada.

```sh
# senha.txt: uma senha longa, legível só pelo administrador (chmod 600).
GPG="gpg --batch --pinentry-mode loopback --passphrase-file senha.txt"

docker compose exec -T db pg_dump -U hypinu -Fc hypinu |
    $GPG --symmetric --cipher-algo AES256 -o hypinu.dump.gpg

# Confira o nome do volume com `docker volume ls`.
docker compose stop alarik
docker run --rm -v hypinu_alarik:/data alpine tar cz -C /data . |
    $GPG --symmetric --cipher-algo AES256 -o alarik.tgz.gpg
docker compose start alarik
```

Para restaurar o banco:

```sh
$GPG --decrypt hypinu.dump.gpg |
    docker compose exec -T db pg_restore -U hypinu -d hypinu --clean --if-exists
```

## Banco de dados

Sem ORM: SQL escrito à mão com SQLx. Cada mudança de schema é um novo arquivo `crates/server/migrations/NNNN_nome.sql`, embutido no binário e aplicado quando o servidor sobe. Nunca edite uma migration já aplicada.

## Testes

```powershell
cargo test                                  # testes sem banco
cargo test -- --include-ignored             # inclui o fluxo completo, exige DATABASE_URL
# O teste de sala exige o LiveKit no ar e as variáveis LIVEKIT_API_KEY e LIVEKIT_API_SECRET.
# O teste de anexos também exige as variáveis S3_*; sem S3_ENDPOINT ele é pulado.
```

## Licença

[AGPL-3.0](LICENSE).
