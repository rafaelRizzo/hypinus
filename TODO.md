# TODO

## Verificação

Em 2026-11-28 passaram: `cargo test -- --include-ignored` (PostgreSQL e Alarik reais), `cargo clippy -D warnings` e a imagem Docker do servidor.

- [x] Testes e clippy com o código atual
- [x] Teste de integração com PostgreSQL
- [x] Upload, download e limpeza de anexos no Alarik
- [x] `docker compose up --build`
- [ ] Voz de ponta a ponta no cliente: o teste automático mede o envio do microfone e a reprodução da voz recebida; falta ouvir entre duas pessoas
- [ ] Dois clientes conversando, com revisão visual das telas

## Feito (código)

- [x] Convite, registro, login, logout e bloqueio após 5 senhas erradas
- [x] Mensagens em tempo real, resposta com citação e salto, reações, emojis
- [x] Confirmação de leitura no servidor (a tela não mostra mais, a pedido)
- [x] Anexos (imagem, vídeo, arquivo) e mensagens de voz, via Alarik
- [x] Canais de conversa, fórum e Kanban, criados pelo Administrador
- [x] Tópicos, cartões com responsável, colunas editáveis, arrastar e soltar
- [x] Tags da org em tópicos e cartões
- [x] Comunicados com "Li e entendi"
- [x] Webhooks de entrada
- [x] Log de auditoria exportável em CSV
- [x] WebSocket encerra quando a sessão termina
- [x] Editar e apagar mensagens, com o original no log de auditoria
- [x] Busca de mensagens
- [x] Troca de senha, desativação e reativação de Membro
- [x] CI: servidor no Linux, cliente no Windows (nunca executado)
- [x] Backup documentado
- [x] Presença (quem está online)
- [x] Carregar mensagens anteriores
- [x] Sessão salva no cofre do sistema operacional
- [x] Canais privados e mensagens diretas
- [x] Notificações do sistema e contador de não lidas
- [x] Renomear e excluir canais, tópicos, cartões e tags
- [x] Índice de busca (`pg_trgm`) e salto para resultados antigos ou em tópicos
- [x] Lista virtualizada do histórico
- [x] Primeira passada de design (sem revisão visual das telas internas)
- [x] Limpeza de anexos enviados e nunca usados
- [x] Limite por minuto em webhooks e envios de anexo (no servidor, não no proxy)
- [x] Versão da imagem do Alarik fixada por digest
- [x] Várias orgs na mesma instalação, com servidores por org (ADR 0012)
- [x] Sidebar B: seletor de org, trilho de servidores, canais e perfil
- [x] Mensagem apagada some da tela, confirmação ao sair, skeletons e spinners
- [x] Enter nos formulários, entrada elástica dos diálogos, tooltips
- [x] Um diálogo por assunto, tipos de canal explicados, menu no botão direito do servidor
- [x] Foto do servidor (conferir na tela)
- [x] Markdown e blocos de código, realce ao ir até a mensagem, mensagens agrupadas, separador por dia
- [x] Composer de várias linhas, cache de mensagens em memória, endereço 127.0.0.1 (localhost custava 200 ms)
- [x] Tela de abertura e botões destrutivos em vermelho
- [x] Salas de voz com compartilhamento de tela (720p a 1440p, 30 e 60 fps), som do computador sem eco, escolha de microfone e saída
- [x] Envio otimista com "tentar de novo", miniatura antes de enviar, áudio com waveform
- [x] Sons de mensagem nova e de entrada e saída das salas; limite de pessoas por sala
- [ ] Rascunho: o texto não enviado ainda segue entre canais (corrigir)
- [ ] Melhorar a tela da sala antes de entrar (ícone, pessoas e botão soltos no meio)
- [ ] Salvar a fila de envio em disco, para não perder mensagem pendente ao fechar o app
- [ ] Mudar o limite de uma sala já criada

## Antes de expor na internet

- [ ] Ensaiar backup e restauração completos (a cifra está documentada no README, ADR 0014)
- [ ] Cifrar o disco de dados no servidor de produção
- [ ] Ensaiar o deploy no Dokploy (domínios, firewall das portas de mídia)

## Próximos marcos

- [ ] Chat: zoom de imagem, avançar o áudio clicando nas barras, tamanho da fonte, respostas rápidas, botão de ir para o fim, cores nos blocos de código

- [ ] Lista de amigos por servidor
- [ ] Verificar o anel de quem fala: parece acender só com som muito alto (vem do LiveKit; conferir `audio.active_level` do servidor e o ganho do microfone)
- [ ] Câmera nas salas
- [ ] Salas: testar com duas pessoas em máquinas diferentes, e fora da rede local
- [ ] Som do computador fora do Windows
- [ ] Bots configuráveis (detalhar depois)
- [ ] CI do cliente em Linux e macOS, e instaladores

## Depois do MVP

- [ ] SSO (OIDC, LDAP/AD)
- [ ] Gravação de chamadas
- [ ] Políticas de retenção
- [ ] Cargos customizados
