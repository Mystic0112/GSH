//! Da frase reconhecida para o pedido. Puro: sem áudio, sem modelo de linguagem.

/// O que a pessoa pediu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Intent {
    /// Nada além do próprio nome.
    Empty,
    Stop,
    /// Nome do aplicativo, normalizado.
    OpenApp(String),
    ReadScreen,
    AgentStatus,
    /// Clicar, digitar ou apertar tecla: ainda não existe.
    ControlScreen,
    Chat(String),
}

/// Minúsculas, sem acento e sem pontuação, com um espaço entre palavras.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars().flat_map(char::to_lowercase) {
        let ch = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() || c == '+' => c,
            _ => ' ',
        };
        if ch != ' ' || !out.ends_with(' ') {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

fn strip_words<'a>(mut text: &'a str, words: &[&str]) -> &'a str {
    'again: loop {
        for word in words {
            if let Some(rest) = text.strip_prefix(word) {
                if rest.is_empty() || rest.starts_with(' ') {
                    text = rest.trim_start();
                    continue 'again;
                }
            }
        }
        return text;
    }
}

const POLITE: &[&str] = &["por favor", "voce pode", "pode", "consegue", "ai", "entao"];

pub fn parse(heard: &str, name: &str) -> Intent {
    let clean = normalize(heard);
    let name = normalize(name);
    let greeting = strip_words(&clean, &["hey", "ei", "oi", "ola", "e ai"]);
    // A saudação só some quando vem com o nome: "oi, tudo bem?" é conversa.
    let body = if name.is_empty() {
        clean.as_str()
    } else {
        match strip_words(greeting, &[name.as_str()]) {
            rest if rest.len() != greeting.len() => rest,
            _ => clean.as_str(),
        }
    };
    let order = strip_words(body, POLITE);
    if body.is_empty() {
        return Intent::Empty;
    }
    if [
        "para", "pare", "parar", "chega", "cancela", "tchau", "so isso", "encerra", "silencio",
    ]
    .contains(&order)
    {
        return Intent::Stop;
    }
    let first = order.split(' ').next().unwrap_or_default();
    if ["abre", "abra", "abrir", "abri", "inicia", "inicie"].contains(&first) {
        let app = strip_words(
            order.strip_prefix(first).unwrap_or_default().trim(),
            &[
                "o",
                "a",
                "os",
                "as",
                "um",
                "uma",
                "meu",
                "minha",
                "aplicativo",
                "app",
                "programa",
            ],
        );
        let app = app.strip_suffix(" por favor").unwrap_or(app).trim();
        if !app.is_empty() {
            return Intent::OpenApp(app.to_owned());
        }
    }
    if [
        "clica", "clique", "clicar", "digita", "digite", "digitar", "aperta", "aperte",
    ]
    .contains(&first)
    {
        return Intent::ControlScreen;
    }
    let has = |words: &[&str]| order.split(' ').any(|word| words.contains(&word));
    if has(&["tela"])
        && has(&[
            "le", "leia", "ler", "ve", "veja", "ver", "olha", "olhe", "que", "descreve",
            "descreva", "resume", "resuma",
        ])
    {
        return Intent::ReadScreen;
    }
    if has(&["agentes", "agente"]) && has(&["status", "estado", "como", "fazendo", "quantos"]) {
        return Intent::AgentStatus;
    }
    // Vai ao modelo como a pessoa falou, com acento e pontuação.
    Intent::Chat(heard.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> Intent {
        parse(text, "Jarvis")
    }

    #[test]
    fn opens_apps_in_brazilian_portuguese() {
        for text in [
            "Hey Jarvis, abre o Spotify.",
            "abra o aplicativo Spotify por favor",
            "Jarvis, você pode abrir o Spotify?",
        ] {
            assert_eq!(p(text), Intent::OpenApp("spotify".into()), "{text}");
        }
        assert_eq!(
            p("abre a calculadora"),
            Intent::OpenApp("calculadora".into())
        );
    }

    #[test]
    fn the_name_is_configurable() {
        assert_eq!(
            parse("Ei Gorila, abre o Paint", "Gorila"),
            Intent::OpenApp("paint".into())
        );
        assert_eq!(parse("Gorila", "Gorila"), Intent::Empty);
        assert_eq!(
            parse("Oi, tudo bem?", ""),
            Intent::Chat("Oi, tudo bem?".into())
        );
    }

    #[test]
    fn screen_agents_stop_and_control() {
        assert_eq!(p("Lê a tela"), Intent::ReadScreen);
        assert_eq!(p("o que tem na minha tela?"), Intent::ReadScreen);
        assert_eq!(p("como estão os agentes"), Intent::AgentStatus);
        assert_eq!(p("pare"), Intent::Stop);
        assert_eq!(p("clica no botão enviar"), Intent::ControlScreen);
    }

    #[test]
    fn everything_else_is_conversation_with_the_original_text() {
        assert_eq!(
            p("Quanto é 2 mais 2?"),
            Intent::Chat("Quanto é 2 mais 2?".into())
        );
        // "para" no meio de uma frase não encerra.
        assert_eq!(
            p("Me dá uma ideia para o jantar"),
            Intent::Chat("Me dá uma ideia para o jantar".into())
        );
    }
}
