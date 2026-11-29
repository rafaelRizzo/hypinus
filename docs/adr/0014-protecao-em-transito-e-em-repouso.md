# Proteção em trânsito e em repouso, sem ponta a ponta

Complementa o ADR 0003, reavaliado e mantido: ponta a ponta (MLS) tiraria do produto a busca, a auditoria com o texto original, o histórico para quem entra depois e a recuperação em um aparelho novo, e uma versão só para mensagens diretas deixaria a Empresa sem auditar parte das conversas. O reforço é feito onde não custa recurso: TLS obrigatório fora do próprio computador, discos do banco e dos anexos cifrados pelo sistema operacional, e backups cifrados.

## Consequences

Quem administra a máquina consegue ler o conteúdo. Se um dia o conteúdo precisar ser protegido do próprio operador da Instância, é uma decisão nova, e cara depois que houver histórico. Em chamadas, a cifra de ponta a ponta do LiveKit pode ser avaliada à parte.
