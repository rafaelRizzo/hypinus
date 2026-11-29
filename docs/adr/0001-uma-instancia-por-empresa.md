# Uma instância por empresa, sem federação
> A parte "uma instalação por empresa" foi substituída pelo [ADR 0012](0012-varias-empresas-por-instalacao.md).

O produto é somente self-host. Cada instalação atende exatamente uma empresa: não há múltiplos "servidores" como no Discord, nem comunicação entre instâncias. Isso simplifica modelo de dados, permissões e interface, ao custo de tornar multi-tenancy e federação mudanças caras no futuro.
