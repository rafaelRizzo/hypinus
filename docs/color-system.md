# Sistema de cores

Retrato do que o cliente usa hoje: temas escuro (padrão) e claro, escala `neutral` do Tailwind, sem cor de marca. A troca fica em **Minha conta**, aba **Tema**, e a escolha fica no computador. A fonte é `crates/client/src/ui/theme.rs` (`DARK` e `LIGHT`): ao mudar lá, atualize aqui.

Use sempre o token (`cx.theme().x`), nunca o hex direto na tela.

| Token | Escuro | Claro | Para quê |
|---|---|---|---|
| `background`, `title_bar` | `#0A0A0A` | `#FFFFFF` | Fundo |
| `sidebar` | `#111111` | `#FAFAFA` | Painéis soltos (canais, membros) |
| `foreground`, `popover_foreground`, `caret` | `#F5F5F5` | `#171717` | Texto |
| `border`, `input` | `#262626` | `#E5E5E5` | Linhas e bordas |
| `muted` | `#171717` | `#F5F5F5` | Cards, blocos, faixas de diálogo |
| `muted_foreground` | `#A3A3A3` | `#737373` | Texto secundário |
| `popover` | `#262626` | `#FFFFFF` | Menus e tooltips |
| `ring` | `#A3A3A3` | `#A3A3A3` | Foco |
| `primary` / hover / active | `#F5F5F5` / `#E5E5E5` / `#D4D4D4` | `#171717` / `#262626` / `#404040` | Ação principal |
| `primary_foreground` | `#0A0A0A` | `#FAFAFA` | Texto sobre `primary` |
| `secondary` / hover | `#262626` / `#404040` | `#F0F0F0` / `#F2F2F2` | Botão secundário |
| `accent` | `#404040` | `#F2F2F2` | Sob o mouse |
| `secondary_active` | `#252525` | `#F2F2F2` | Item escolhido, igual ao que está sob o mouse |
| `sidebar_foreground` | `#D4D4D4` | `#404040` | Texto da barra lateral |
| `danger` | `#F87171` | `#DC2626` | Falhas e ações destrutivas, nada mais |
| `overlay` | preto 55% | preto 35% | Escurece o app atrás de diálogos |

Herdado do `gpui-component`, sem ajuste nosso: `success` (verde), para online e quem está falando.

## Cores fora do tema

Definidas direto nas telas, candidatas a virar token:

| Onde | Cor | Para quê |
|---|---|---|
| `ui/widgets.rs`, `avatar` | `hsl(matiz do nome, 50%, 45%)`, texto branco | Avatar |
| `ui/forum.rs`, `tag_color` | `hsl(matiz, 65%, 45%)`, texto branco | Tags |

Matizes das tags: red 0, orange 30, yellow 50, green 130, blue 215, qualquer outro nome 275.

A coroa do dono (`crates/client/assets/crown.svg`) é dourada, `#EAB308`, nos dois temas.

Status (`crates/client/assets/status-*.svg`, como no Discord): Disponível `#3BA55D`, Ausente `#F0B232` (lua), Não perturbar `#ED4245` (com traço), Invisível e offline anel `#80848E`.

## Outros valores do tema

- Raio: 6 px.
- Texto base: 15 px.
- Atraso do tooltip: 150 ms.

## Regras

- Destacar com o fundo, nunca com faixa na borda esquerda.
- Ação destrutiva: vermelho e com confirmação.
- Botão é criado com `btn` (cursor de ponteiro) e desligado com `inactive`.
- O ícone do app (`crates/client/assets/hypinu.ico` e `.svg`, espiral de dois braços) usa N950 no fundo e N100 no traço.
