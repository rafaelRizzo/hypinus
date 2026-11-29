# Anexos no Alarik (S3)

Substitui a parte de anexos em disco do ADR 0005. Imagens, vídeos, mensagens de voz e outros anexos ficam no Alarik, um object storage compatível com S3 que sobe como contêiner junto da instalação, por decisão do dono do projeto.

## Consequences

- A instalação ganha um serviço, e o backup passa a ser o dump do PostgreSQL mais o volume `/app/Storage` do Alarik.
- O Alarik está em beta (1.0.0-beta-17 em 2026-11). O servidor deve usar apenas operações S3 básicas, para permitir trocar o storage.
