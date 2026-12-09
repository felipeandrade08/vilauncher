## O que mudou

**Shader heap NVIDIA: a verificação não fica mais vermelha à toa**
- Em alguns PCs, a leitura do `larp.exe nv-profile` dizia "não configurado" mesmo com a correção aplicada. O jogo, ao abrir, recebia os 2048 MiB normalmente.
- Agora o launcher também lê o que o próprio jogo registra no começo do log (`shader heap: 2048 MiB, from the driver profile`) e confia nele: é o valor que vale quando o jogo abre.
- Depois de aplicar a correção, a linha fica como **aplicada** até a próxima partida. Se o jogo registrar 512 MiB, ela volta a pedir a correção.

## Como usar

Baixe o `VILAUNCHER.exe` abaixo e abra. Não precisa instalar.
