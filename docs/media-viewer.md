# Visualizador de mídia

Áudio MP3, AAC/M4A, FLAC, Ogg/Vorbis e WAV é reproduzido dentro do viewer com `rodio` 0.21.1 e os decodificadores Symphonia correspondentes. O player começa pausado, oferece play/pause, posição e volume, pausa quando a janela perde foco ou a aba deixa de estar ativa e é descartado ao fechar a última aba do arquivo. Opus não tem decoder no rodio usado aqui e abre no player do sistema.

Vídeo é encaminhado ao aplicativo padrão do sistema. O iced 0.14 usado pelo GSH não inclui renderizador nem controles de vídeo; adicionar um backend nativo leve e portátil exigiria dependências específicas de plataforma. O fallback abre o arquivo em um player instalado pelo usuário.

No Linux, a reprodução de áudio precisa de um dispositivo de saída compatível com CPAL/ALSA ou PipeWire. Se a inicialização falhar, o viewer mostra o erro retornado pelo backend.
