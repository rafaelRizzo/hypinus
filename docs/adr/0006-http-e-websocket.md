# HTTP/JSON para ações, WebSocket para eventos

O cliente executa ações e lê histórico por HTTP/JSON e recebe eventos por um WebSocket, que o servidor fecha em qualquer problema: o cliente reconecta e recarrega o histórico. gRPC foi descartado por adicionar complexidade sem ganho nesta escala e por atravessar pior proxies corporativos. Voz usará um canal próprio.
