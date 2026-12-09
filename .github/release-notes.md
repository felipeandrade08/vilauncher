## O que mudou

**Painel ao vivo funcionando com o LarpCity**
- O painel lia o `logs\play.log`, mas esse arquivo só existe quando o jogo é aberto pelo atalho do próprio LarpCity. Aberto pelo VILAUNCHER, o jogo escreve no `vilauncher-ultimo.log`. Agora o launcher lê esse arquivo: o FPS ao vivo, o aviso de "Shaders prontos" e o histórico de desempenho voltam a funcionar.
- O leitor de log não relê mais o arquivo do começo enquanto ele cresce.

**Tela de crash mais útil**
- Mostra o trecho do log onde o jogo caiu, e não o envio do relatório que vem depois.
- Sem os códigos de cor de terminal no meio do texto.
- A dica sobre placas AMD RX 9000 só aparece para quem tem placa AMD.
- Nova dica: se o jogo caiu logo depois de trocar o upscaler ou a geração de quadros com ele aberto, troque essas opções com o jogo fechado.

## Como usar

Baixe o `VILAUNCHER.exe` abaixo e abra. Não precisa instalar.
