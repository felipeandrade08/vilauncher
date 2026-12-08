# VILAUNCHER

Launcher para o [LarpCity](https://github.com/larpcity/larp), em Rust (mesma linguagem do LarpCity) com interface egui.

- `core/`: lógica sem interface (busca no PC, verificação, atualização com SHA-256, plano de execução, diagnóstico de erros). Testes: `cargo test -p vilauncher-core`.
- `app/`: a janela (abas Jogar, Verificação, Atualizações, Ajustes).

## Compilar no Windows

```
cargo build --release
```

O executável sai em `target/release/vilauncher.exe`.
