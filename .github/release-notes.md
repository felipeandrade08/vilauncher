## O que mudou

**Painel de desempenho**
- **Ao vivo** (aba Jogar, com o jogo aberto): FPS e tempo por quadro, placa de vídeo (uso, temperatura, consumo em watts e clock), VRAM, RAM e uso do processador, atualizados a cada segundo.
- O FPS vem do próprio LarpCity (o `play.log`, a cada 5 segundos) e só conta depois que os shaders terminam de compilar.
- Temperatura, consumo e clock da placa vêm do driver da NVIDIA (NVML). Em placas AMD e Intel, o uso e a VRAM vêm do LarpCity.
- **Última sessão** (topo da aba Jogar): FPS médio, pior trecho e máximo, temperatura máxima da placa, VRAM e RAM no pico, processador e os gráficos usados.
- **Histórico de desempenho** (Ajustes): média de FPS por configuração de gráficos nesta placa, a melhor primeiro, com botão **Usar** para reaplicar.
- Ao fechar o jogo, o aviso mostra o FPS médio da sessão.

A temperatura do processador ainda não aparece: o Windows não informa sem um programa como HWiNFO ou MSI Afterburner. A leitura pelo RivaTuner/Afterburner vem numa próxima versão.

## Como usar

Baixe o `VILAUNCHER.exe` e abra. O `SHA256.txt` tem o hash para conferir o arquivo.
