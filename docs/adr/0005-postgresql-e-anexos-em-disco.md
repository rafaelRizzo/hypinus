# PostgreSQL com anexos em disco

> A parte sobre anexos foi substituída pelo [ADR 0008](0008-anexos-no-alarik-s3.md).

O servidor usa Axum e SQLx sobre PostgreSQL, inclusive para busca textual, e guarda anexos no disco local. SQLite foi descartado por limitar escrita concorrente e busca na escala alvo (cerca de 1.000 usuários simultâneos em um servidor), e S3/MinIO por adicionar um serviço à instalação self-host.
