# Administrador não lê canais privados nem mensagens diretas pelo app

Quem vê um Canal é definido em um único lugar (a função `can_see` no banco), e ser Administrador não dá acesso. Excluir canais e tópicos apenas os esconde. A auditoria exigida pela empresa fica no log, que guarda o texto original de mensagens editadas ou apagadas, inclusive de conversas privadas, e no próprio banco de dados.

## Consequences

Não há hoje uma tela para o Administrador ler conversas privadas. Se a empresa exigir isso, será uma exportação explícita e registrada no log de auditoria, nunca acesso silencioso.
