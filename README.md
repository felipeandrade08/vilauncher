# VILAUNCHER

Launcher para o [LarpCity](https://github.com/larpcity/larp), feito em Rust (a mesma linguagem do LarpCity) com interface [egui](https://github.com/emilk/egui). Um único `.exe`, sem instalar nada.

O launcher não contém nem baixa arquivos do jogo.

## O que faz

- **Jogar:** acha sozinho a pasta do jogo e o LarpCity no PC, com perfil (Series S/X) e controle (teclado, Xbox, PlayStation).
- **Desempenho:** lê a GPU, a VRAM, o processador, a RAM e o monitor, e ajusta o jogo pelo hardware: DLSS/FSR, geração de quadros, Reflex, texturas, streaming e resolução. Usa só opções documentadas do LarpCity. Também confere opções do Windows (HAGS, Modo de Jogo) e usa o plano de energia de alto desempenho enquanto o jogo está aberto.
- **Verificar:** confere os arquivos do jogo, o pacote do LarpCity, os saves, o shader heap da NVIDIA e a GPU dedicada, com botão de correção para cada problema.
- **Atualizar:** baixa e instala o LarpCity das releases oficiais, com o Codeberg como espelho reserva. Só instala se o SHA-256 conferir.
- **Erros explicados:** quando o jogo fecha com erro, lê o código de saída, o `play.log` e o `crashes.log`, e diz o que fazer.
- **Backups dos saves** antes de jogar e de atualizar, com restauração.
- **Mods:** liga e desliga mods da pasta `mods\` sem apagar nada.
- Atalhos, janela única e atualização automática do próprio launcher.

## Estrutura

- `core/`: lógica sem interface. Testes: `cargo test -p vilauncher-core`.
- `app/`: a janela.

## Compilar no Windows

```
cargo build --release
```

O executável sai em `target/release/vilauncher.exe`.

## Publicar uma versão

1. Mude `version` em `app/Cargo.toml` (por exemplo `1.3.0`).
2. Depois do merge no `main`: `git tag v1.3.0 && git push origin v1.3.0`.

A Action `Release` compila no Windows e publica `VILAUNCHER.exe` com o SHA-256 nas notas. Os launchers instalados encontram a nova versão sozinhos.
