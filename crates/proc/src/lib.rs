//! Lançamento de processos filhos sem janela de console no Windows.
//!
//! Um app gráfico que chama `Command::new("git")` no Windows abre um console
//! piscando a cada processo. `CREATE_NO_WINDOW` evita isso. Nas outras
//! plataformas o método não faz nada.

use std::process::Command;

/// Extensão de [`Command`] que esconde o console do processo filho.
pub trait HideConsole {
    /// Impede que o filho abra uma janela de console (só tem efeito no Windows).
    fn hide_console(&mut self) -> &mut Self;
}

impl HideConsole for Command {
    fn hide_console(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            /// `CREATE_NO_WINDOW` da API do Windows.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            self.creation_flags(CREATE_NO_WINDOW);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::HideConsole;
    use std::process::Command;

    #[test]
    fn hide_console_keeps_the_command_usable() {
        let mut command = Command::new("rustc");
        command.hide_console().arg("--version");
        assert_eq!(command.get_program(), "rustc");
    }
}
