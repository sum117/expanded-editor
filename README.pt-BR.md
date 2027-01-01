# Expanded Editor

[English](README.md) · **Português**

Um editor em janela inteira pro Discord, feito pra quem escreve post longo. Eu escrevo RP e ficção em canal de Discord faz anos, e a caixinha de mensagem nunca foi lugar pra isso. Então fiz uma página de escrita de verdade que abre em cima do chat e manda o texto pro canal quando você termina. Ela faz parte da minha versão do [Serein](https://github.com/ViceVerse-cz/Serein), um cliente nativo do Discord escrito em Rust.

![O Expanded Editor em ação](media/demo.gif)

## Como usar

Abre pelo **+** da caixa de mensagem, em **Editor expandido**, ou com **Ctrl+Shift+O**. O editor abre com o que já tava escrito no chat, e tudo que você escreve continua na caixa de mensagem quando fecha com **Esc**.

## Novidades

1. **Escrever e Prévia.** A prévia mostra o texto do jeito que o chat vai mostrar, e onde cada mensagem termina. **Ctrl+Shift+P** alterna.
2. **Formatação.** Negrito, itálico, sublinhado, tachado, spoiler, código, título (aperta de novo pra diminuir), subtexto, citação, lista e travessão pra diálogo. **Ctrl+B**, **Ctrl+I** e **Ctrl+U** funcionam, e o **Ctrl+Z** desfaz tudo direitinho. Menção e nome de `:emoji:` completam enquanto você digita.
3. **Contagem.** Palavras, caracteres contra o limite do Discord e tempo de leitura, no rodapé.
4. **Meta de palavras.** Três metas que você ajusta no menu **Aa** (1.000, 2.000 e 2.500 por padrão). Uma barrinha enche enquanto você escreve e avisa quando bate a meta.
5. **Modo calmo.** **Ctrl+Shift+F** some com tudo menos o texto. A linha que você tá escrevendo fica no meio da tela, e a barra de cima só volta quando mexe o mouse. **Esc** sai do modo calmo primeiro, depois fecha.
6. **Tipografia.** Quatro fontes (Interface, Serifada, Escritor e Monoespaçada) e tamanho de 15 a 22, com a largura da linha ajustada pra cada uma. A Escritor usa a iA Writer se você tiver instalada.
7. **Mensagem longa.** Passou do limite (2.000 caracteres, ou 4.000 com Nitro)? O botão vira **Enviar 2 mensagens** e o texto é dividido em parágrafo, depois linha, frase e palavra. Bloco de código que precisa ser cortado é fechado e aberto de novo. Se você tava respondendo alguém, só a primeira mensagem vai como resposta.
8. **Slowmode.** Em canal com slowmode, o editor espera o tempo entre uma mensagem e outra e mostra a contagem no botão.
9. **Nada se perde.** O rascunho é o mesmo da caixa de mensagem e salva enquanto você escreve. Rascunho longo continua lá depois de reiniciar. Se um envio falhar no meio, o que já foi fica enviado e o resto continua no editor pra tentar de novo.
10. **Mensagens recentes.** Um painel do lado com as últimas mensagens do canal e um botão pra citar.

**Ctrl+Enter** envia.

## Instalação

O editor é compilado junto com o Serein. Você vai precisar de [git](https://git-scm.com) e [do que o Serein precisa pra compilar](https://github.com/ViceVerse-cz/Serein/blob/main/CONTRIBUTING.md#prerequisites).

```bash
git clone https://github.com/ViceVerse-cz/Serein
git clone https://github.com/sum117/expanded-editor
./expanded-editor/add-to-serein.sh Serein
cd Serein
cargo run --release --locked
```

O script escolhe a versão do Serein pra qual o editor foi feito. Pra ver com conversas inventadas e sem conta:

```bash
cargo run --locked --features demo -- --demo
```

Pra atualizar, limpa a pasta do Serein, depois roda o script e compila de novo:

```bash
git -C expanded-editor pull
git -C Serein reset --hard
git -C Serein clean -fd crates
./expanded-editor/add-to-serein.sh Serein
```

## Limitações

1. O editor só manda texto. Anexos ficam na caixa de mensagem.
2. Eu uso no Linux. Ainda não foi testado no Windows nem no macOS.
3. O Serein não é feito pelo Discord, e os termos do Discord não permitem cliente não oficial. Use por sua conta e risco.

## O código

- [`src/expanded_editor`](src/expanded_editor) é o editor: a página, a formatação, a divisão e o envio.
- [`serein.patch`](serein.patch) liga o editor ao Serein: o atalho, as configurações, os rascunhos longos, as fontes e as traduções.

Os testes rodam dentro do Serein:

```bash
cargo test --locked -p ui expanded_editor
```

Licença GPL-3.0-or-later. O Serein em si é MIT ou Apache-2.0.

Feito pra quem escreve post de 3 mil palavras num canal do Discord e não se arrepende de nada.
