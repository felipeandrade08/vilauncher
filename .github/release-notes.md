## O que mudou

**larp-amd dentro do launcher**
- Em Atualizações, a nova escolha **Versão do jogo**: **LarpCity** (o projeto principal, com os canais NVIDIA e AMD de teste) ou **larp-amd**, o fork da comunidade feito para Radeon RX 6000, 7000 e 9000.
- Cada versão fica na sua própria pasta (`Larp\` e `Larp-AMD\`), com cache e saves separados. Trocar de uma para a outra não mexe na outra.
- O larp-amd é baixado da release que o autor marca como a mais recente (testes e versões retiradas ficam de fora) e só é instalado se o SHA-256 bater com o das notas.
- **Opções do larp-amd** em Ajustes, as mesmas do launcher dele: limite de FPS (60 por padrão), correção de travamento AMD, largura de onda dos shaders, versão da geração FSR, mouse do Darner e dados de travamento da placa.
- Gráficos se adaptam: no larp-amd somem MVFG, DittoSR e 5x/6x, e aparece o **AMD Anti-Lag 2** nas Radeon.
- O painel de desempenho lê o FPS do larp-amd do lugar certo.
- Numa placa AMD usando o LarpCity, o launcher sugere o larp-amd.

**Correção**
- Cada aba tem a sua rolagem: antes uma aba abria rolada onde a outra tinha parado.

## Como usar

Baixe o `VILAUNCHER.exe` e abra. O `SHA256.txt` tem o hash para conferir o arquivo.
