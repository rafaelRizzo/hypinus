# Anexos trafegam direto com o storage, por URL assinada

O cliente envia e baixa anexos direto no Alarik com URLs assinadas de curta duração, e o servidor confere o tamanho do objeto antes de vinculá-lo à mensagem. Passar os bytes pelo servidor manteria o storage fora da rede, mas gastaria memória e banda do servidor com vídeos de até 100 MB.

## Consequences

O Alarik precisa de um endereço acessível aos clientes, com HTTPS fora de `localhost`.
