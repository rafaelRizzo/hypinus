# SQLx sem ORM

O acesso ao banco é SQL escrito à mão com SQLx, e as migrations são arquivos SQL embutidos no binário e aplicados na inicialização. Um ORM (Diesel, SeaORM) foi descartado: o schema é pequeno, a busca depende de recursos do PostgreSQL e a atualização de uma instalação self-host deve exigir apenas trocar o servidor.
