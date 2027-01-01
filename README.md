# Expanded Editor

**English** · [Português](README.pt-BR.md)

A full-window editor for Discord, made for long posts. I've been writing roleplay and fiction in Discord channels for years, and the little message box was never the place for it. So I made a real writing page that opens over the chat and sends the text to the channel when you're done. It is part of my build of [Serein](https://github.com/ViceVerse-cz/Serein), a native Discord client written in Rust.

![Expanded Editor in action](media/demo.gif)

## How to use it

Open it from the **+** in the message box, under **Expanded Editor**, or with **Ctrl+Shift+O**. The editor opens with whatever was already typed in the chat, and everything you write is still in the message box when you close it with **Esc**.

## Features

1. **Write and Preview.** The preview shows the text the way the chat will show it, and where each message ends. **Ctrl+Shift+P** switches.
2. **Formatting.** Bold, italic, underline, strikethrough, spoiler, code, heading (press again for smaller), subtext, quote, list, and an em dash for dialogue. **Ctrl+B**, **Ctrl+I** and **Ctrl+U** work, and **Ctrl+Z** undoes all of it properly. Mentions and `:emoji:` names complete while you type.
3. **Counts.** Words, characters against Discord's limit, and reading time, in the footer.
4. **Word goals.** Three goals you set in the **Aa** menu (1,000, 2,000 and 2,500 by default). A thin bar fills as you write and tells you when you hit it.
5. **Calm mode.** **Ctrl+Shift+F** hides everything but the text. The line you're writing stays in the middle of the screen, and the top bar only comes back when you move the mouse. **Esc** leaves calm mode first, then closes.
6. **Typography.** Four faces (Interface, Serif, Writer and Monospace) and sizes from 15 to 22, with the line width tuned for each one. Writer uses iA Writer if you have it installed.
7. **Long messages.** Over the limit (2,000 characters, or 4,000 with Nitro)? The button turns into **Send 2 messages** and the text gets split at a paragraph, then a line, a sentence, a word. A code block that has to be cut is closed and opened again. If you were replying to someone, only the first message goes out as the reply.
8. **Slowmode.** In a slowmode channel, the editor waits out the cooldown between messages and shows the countdown on the button.
9. **Nothing gets lost.** The draft is the same one as the message box and saves while you write. Long drafts are still there after a restart. If a send fails halfway, what went out stays sent and the rest stays in the editor so you can try again.
10. **Recent messages.** A side panel with the channel's latest messages and a button to quote them.

**Ctrl+Enter** sends.

## Install

The editor is built together with Serein. You'll need [git](https://git-scm.com) and [what Serein needs to build](https://github.com/ViceVerse-cz/Serein/blob/main/CONTRIBUTING.md#prerequisites).

```bash
git clone https://github.com/ViceVerse-cz/Serein
git clone https://github.com/sum117/expanded-editor
./expanded-editor/add-to-serein.sh Serein
cd Serein
cargo run --release --locked
```

The script picks the version of Serein that the editor was made for. To see it with made-up conversations and no account:

```bash
cargo run --locked --features demo -- --demo
```

To update, clean the Serein folder, then run the script and the build again:

```bash
git -C expanded-editor pull
git -C Serein reset --hard
git -C Serein clean -fd crates
./expanded-editor/add-to-serein.sh Serein
```

## Limitations

1. The editor only sends text. Attachments stay in the message box.
2. I use it on Linux. It hasn't been tried on Windows or macOS.
3. Serein is not made by Discord, and Discord's terms don't allow unofficial clients. Use it at your own risk.

## The code

- [`src/expanded_editor`](src/expanded_editor) is the editor: the page, the formatting, the splitting and the sending.
- [`serein.patch`](serein.patch) connects it to Serein: the shortcut, the settings, long drafts, fonts and the translations.

The tests run inside Serein:

```bash
cargo test --locked -p ui expanded_editor
```

Licensed GPL-3.0-or-later. Serein itself is MIT or Apache-2.0.

Made for people who write 3,000-word posts in a Discord channel and regret nothing.
