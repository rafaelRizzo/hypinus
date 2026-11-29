# Hypinus

Comunicação interna de equipes, instalada e operada pela própria empresa.

## Language

**Instância** (`Instance`):
Uma instalação do Hypinus, que atende uma ou várias **Empresas**.
_Avoid_: Servidor (a máquina), tenant

**Empresa** (`Company`):
Organização isolada das demais dentro de uma **Instância**.
_Avoid_: Tenant, organização, conta

**Servidor** (`Server`):
Agrupamento de **Canais** de uma **Empresa**, visível só para os **Membros** adicionados a ele.
_Avoid_: Guild, workspace, setor

**Membro** (`Member`):
Uma pessoa com conta em uma **Instância**, que participa de zero ou mais **Empresas**.
_Avoid_: Usuário, cliente

**Dono** (`Owner`):
O **Membro** que criou a **Instância** e é o único que cria **Empresas**. Não tem acesso ao conteúdo delas por isso.

**Administrador** (`Admin`):
Um **Membro** que gerencia uma **Empresa** e pode auditá-la.

**Convite** (`Invite`):
Autorização para entrar em um **Servidor** de uma **Empresa**, criando a conta se preciso.

**Canal** (`Channel`):
Espaço de conversa nomeado dentro de um **Servidor**, público (aberto a todos do **Servidor**) ou privado (só para convidados do canal).
_Avoid_: Sala, grupo

**Sala** (`Room`):
Um **Canal** em que **Membros** conversam por voz e mostram a tela enquanto estão dentro.
_Avoid_: Chamada, reunião, call

**Mensagem direta** (`DirectMessage`):
Conversa privada entre **Membros**, fora dos **Canais**.
_Avoid_: DM, chat privado

**Tópico** (`Topic`):
Assunto com título dentro de um **Canal** de fórum ou Kanban, com mensagens próprias.
_Avoid_: Thread, post

**Cartão** (`Topic` com coluna):
Um **Tópico** que está em uma **Coluna** de um **Canal** Kanban e pode ter um **Membro** responsável.
_Avoid_: Tarefa, ticket

**Coluna** (`Column`):
Etapa nomeada de um **Canal** Kanban.

**Tag** (`Tag`):
Etiqueta de nome e cor, da **Instância**, aplicada a **Tópicos**.
_Avoid_: Label, categoria

**Anexo** (`Attachment`):
Arquivo enviado junto de uma mensagem.

**Mensagem de voz** (`VoiceMessage`):
**Anexo** de áudio gravado dentro do próprio chat.
_Avoid_: Chamada de voz, áudio ao vivo

**Reação** (`Reaction`):
Um emoji que um **Membro** marca em uma mensagem.

**Confirmação de leitura** (`ReadReceipt`):
Registro de até onde um **Membro** leu uma conversa.
_Avoid_: Visto

**Mensagem fixada** (`Pin`):
Uma mensagem que qualquer **Membro** com acesso à conversa deixou à mão no topo dela.
_Avoid_: Destaque, favorito

**Comunicado** (`Announcement`):
Mensagem que pede a cada destinatário uma confirmação explícita de leitura.
_Avoid_: Aviso, anúncio

**Webhook** (`Webhook`):
Entrada por onde um sistema externo publica mensagens em um **Canal**.

**Log de auditoria** (`AuditLog`):
Histórico exportável das ações relevantes na **Instância**, consultado pelo **Administrador**.

**Presença** (`Presence`):
Indicação de que um **Membro** está conectado ou não, com o status que ele escolheu mostrar: Disponível, Ausente, Não perturbar ou Invisível. Quem está Invisível aparece como offline para os outros.
