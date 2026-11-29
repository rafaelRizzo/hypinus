# Várias empresas na mesma instalação, cada uma com servidores

Substitui o ADR 0001 no ponto "uma instalação por empresa". Uma instalação do Hypinus atende várias Empresas, cada Empresa tem seus Servidores, e os Canais pertencem a um Servidor. Um Membro só vê os Servidores a que foi adicionado. A alternativa de uma instalação por empresa, com o cliente conectando em várias, foi recomendada pelo isolamento natural dos dados e recusada pelo dono do projeto. Continua sem federação entre instalações.

## Regras

- A conta é da Instância: um login pode participar de várias Empresas.
- Só o Dono da instalação cria Empresas. Ele pode participar como Administrador ou apenas gerar o convite do Administrador, sem acesso ao conteúdo.
- Administração e desativação valem por Empresa.
- Mensagens diretas, comunicados, tags, convites, anexos, auditoria, busca e presença são por Empresa.
- Eventos de conta (login, senha) pertencem à Instância e não aparecem na auditoria exportada por uma Empresa.

## Consequences

O isolamento entre Empresas depende do código: a função SQL `can_see` e o módulo `access.rs` são os únicos lugares que decidem acesso, todo evento tem uma lista de destinatários, e o teste `isolation` cobre vazamentos entre Empresas.

As migrations anteriores foram unidas em um schema único, porque nenhuma instalação real as tinha aplicado.
