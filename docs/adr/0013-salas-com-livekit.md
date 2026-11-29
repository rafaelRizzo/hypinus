# Salas de voz, câmera e tela com LiveKit self-host

As chamadas usam um servidor LiveKit hospedado junto da instalação, em vez de implementar sinalização e SFU próprios: o servidor do Hypinus só decide quem pode entrar e emite o token da sala, e a mídia vai direto entre os clientes e o LiveKit.

## Escopo da primeira versão

- Tipo novo de Canal, "Sala", dentro de um Servidor: entrar, sair e ver quem está dentro. Chamada em mensagem direta fica para depois.
- Permissão igual à dos outros Canais (`can_see`): o Administrador cria, pública ou privada.
- Até 25 participantes. Mais de uma pessoa pode compartilhar a tela, e cada um escolhe qual assiste.
- Sem gravação.
- Primeiro neste computador e na rede local. Pela internet exige domínio, portas UDP abertas e TURN.

## Como ficou

Voz pelo módulo de áudio nativo do WebRTC (eco, ruído e dispositivos). O som do computador é capturado excluindo o processo do próprio app. Quem está em cada sala é consultado pelo servidor no LiveKit a cada 2 segundos, e o mesmo laço remove quem perdeu o acesso ao Canal. A câmera ficou para depois.

## Consequences

O cliente passa a depender do SDK em Rust do LiveKit e de uma biblioteca WebRTC pré-compilada, o que aumenta o tempo de build e o tamanho do instalador. Desenhar vídeo e capturar a tela no GPUI é o risco principal: um protótipo vem antes do restante.
