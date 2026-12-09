//! Transforma um codigo de saida + logs numa explicacao em portugues, com o
//! que fazer. Baseado em docs/troubleshooting-and-crashes.md do LarpCity.

use crate::validate::Fix;

#[derive(Clone, Debug)]
pub struct Diagnosis {
    pub title: String,
    pub message: String,
    pub steps: Vec<String>,
    pub fix: Option<Fix>,
}

fn d(title: &str, message: &str, steps: &[&str], fix: Option<Fix>) -> Diagnosis {
    Diagnosis {
        title: title.into(),
        message: message.into(),
        steps: steps.iter().map(|s| s.to_string()).collect(),
        fix,
    }
}

pub fn hex(code: i32) -> String {
    format!("0x{:08X}", code as u32)
}

/// `heap_mb`: tamanho recomendado do shader heap para esta GPU.
pub fn diagnose(code: i32, play_log: &[String], crashes_log: &[String], heap_mb: u32, nvidia: bool) -> Diagnosis {
    let log = play_log.join("\n").to_lowercase();
    let crashes = crashes_log.join("\n").to_lowercase();

    // Mensagens do log valem mais que o codigo.
    if log.contains("no replacement shaders") {
        return d(
            "Pacote do LarpCity incompleto",
            "O larp.exe não achou a pasta bin\\shader-replace.",
            &["Instale o pacote FULL pela aba Atualizações (seus saves são mantidos)."],
            Some(Fix::InstallRuntime),
        );
    }
    if log.contains("unsupported gpu") || code == 78 {
        return d(
            "Placa de vídeo sem ray tracing",
            "O LarpCity precisa de uma GPU com ray tracing no DirectX 12 (RTX 20 ou mais nova, RX 6000 ou mais nova).",
            &["Placas GTX 10/16 e mais antigas não são suportadas."],
            None,
        );
    }
    if crashes.contains("+0x3e42541") {
        return d(
            "Arquivo de texturas faltando",
            "O jogo não achou data\\ttdb\\graphics\\ttdb_graphics.ttpf.",
            &["Copie de novo a pasta data\\ttdb\\graphics\\ do seu console; o arquivo deve ter 34.411.776 bytes."],
            None,
        );
    }
    if crashes.contains("+0x247af2d") {
        return d(
            "Resolução personalizada",
            "Uma linha 'resolution = ...' no settings.ini derrubou o jogo na inicialização.",
            &["Atualize o LarpCity (aba Atualizações) ou apague a linha resolution do settings.ini."],
            None,
        );
    }
    if crashes.contains("amdxc64.dll") {
        return d(
            "Erro no driver AMD ao compilar shaders",
            "O compilador de shaders da AMD falhou.",
            &["Use o canal AMD na aba Atualizações.", "Limpe o cache de shaders e abra de novo."],
            Some(Fix::ClearCache),
        );
    }
    if log.contains("watertarget") {
        return gpu_memory(code);
    }

    match code {
        -2005270523 | -2005270522 => {
            if nvidia {
                d(
                    "A placa de vídeo travou (Device Removed)",
                    "Quase sempre é o shader heap da NVIDIA, que vem limitado a 512 MiB.",
                    &[
                        "Clique em Corrigir abaixo (o Windows vai pedir permissão de administrador).",
                        "Com 8–12 GB de VRAM, use o perfil Series S e streaming 2500.",
                        "Deixe o Resizable BAR ligado na BIOS e o 'Agendamento de GPU acelerado' do Windows ligado.",
                    ],
                    Some(Fix::NvidiaHeap(heap_mb)),
                )
            } else {
                d(
                    "A placa de vídeo travou (Device Removed)",
                    "A GPU ficou sem memória ou o driver reiniciou.",
                    &["Use o perfil Series S.", "Em Ajustes, coloque streaming 2500.", "Depois de atualizar o driver, limpe o cache de shaders."],
                    Some(Fix::UseSeriesS),
                )
            }
        }
        -1073740791 => gpu_memory(code),
        -1073741819 => {
            let mut steps = vec![
                "Se aconteceu logo depois de mudar o upscaler ou a geração de quadros com o jogo aberto: mude essas opções com o jogo fechado, em Ajustes → Gráficos.",
                "Atualize o LarpCity na aba Atualizações.",
            ];
            if !nvidia {
                steps.push("Placa AMD RX 9000: use o canal AMD e limpe o cache de shaders.");
            }
            steps.push("Se acontecer sempre no mesmo lugar, mande o vilauncher-ultimo.log no GitHub do LarpCity.");
            d("Acesso inválido à memória", "O jogo tentou ler um endereço que não podia.", &steps, None)
        }
        -2147483645 => d(
            "O jogo parou numa verificação interna",
            "Normalmente é cópia do jogo incompleta ou uma resolução personalizada no settings.ini.",
            &["Rode a Verificação para conferir os arquivos do jogo.", "Atualize o LarpCity."],
            None,
        ),
        -1073741515 => d(
            "Faltam arquivos do Windows",
            "Uma DLL necessária não foi encontrada (0xC0000135).",
            &["Instale o pacote FULL do LarpCity de novo.", "Atualize o Windows e o driver de vídeo."],
            Some(Fix::InstallRuntime),
        ),
        _ => d(
            "O jogo fechou com erro",
            &format!("Código {code} ({}). Esse código não está na lista conhecida.", hex(code)),
            &["Veja o final do log abaixo.", "Se repetir, reporte no GitHub do LarpCity com os logs (larp.exe zip-logs)."],
            None,
        ),
    }
}

fn gpu_memory(_code: i32) -> Diagnosis {
    d(
        "Faltou memória de vídeo / GPU errada",
        "O jogo abriu na placa integrada ou a VRAM acabou (WaterTarget).",
        &[
            "Clique em Corrigir para o larp.exe usar a GPU dedicada.",
            "Use o perfil Series S e, em Ajustes, streaming 2000.",
        ],
        Some(Fix::GpuHighPerformance),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes() {
        let x = diagnose(-2005270523, &[], &[], 2048, true);
        assert_eq!(x.fix, Some(Fix::NvidiaHeap(2048)));
        assert_eq!(diagnose(-1073740791, &[], &[], 1024, true).fix, Some(Fix::GpuHighPerformance));
        assert_eq!(hex(-2005270523), "0x887A0005");
        assert!(diagnose(12345, &[], &[], 1024, false).message.contains("12345"));
    }

    #[test]
    fn logs_win_over_code() {
        let log = vec!["Error: no replacement shaders: none of these folders exists".to_string()];
        assert_eq!(diagnose(1, &log, &[], 2048, true).fix, Some(Fix::InstallRuntime));
        let crash = vec!["EXCEPTION at game+0x3e42541".to_string()];
        assert!(diagnose(-2147483645, &[], &crash, 2048, true).title.contains("texturas"));
    }
}
