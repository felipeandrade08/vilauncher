# VILAUNCHER

**Baixar:** https://vilauncher-roan.vercel.app

Launcher para o [LarpCity](https://github.com/larpcity/larp), em Rust (mesma linguagem do LarpCity) com interface egui.

- `core/`: lógica sem interface (busca no PC, verificação, atualização com SHA-256, plano de execução, diagnóstico de erros). Testes: `cargo test -p vilauncher-core`.
- `app/`: a janela (abas Jogar, Verificação, Atualizações, Ajustes).

## Compilar no Windows

```
cargo build --release
```

O executável sai em `target/release/vilauncher.exe`.

## Releases

A cada push na `main`, o GitHub Actions compila o `VILAUNCHER.exe` no Windows. Se a versão de `app/Cargo.toml` ainda não tem release, ele cria a tag `vX.Y.Z` e publica a release com o `.exe`, um `.zip` e o `SHA256.txt`. Para lançar uma versão nova, suba o número da versão (e o de `app/res/app.rc`) e escreva as novidades em `.github/release-notes.md`.

## Site

`site/` é a página de download, publicada no Vercel a cada push na `main`. Edite `site/template.html` e rode `python3 site/build.py` para gerar o `index.html`.
