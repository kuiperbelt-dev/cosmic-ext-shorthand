<img src="https://raw.githubusercontent.com/kuiperbelt-dev/cosmic-ext-shorthand/main/res/dev.kuiperbelt.Shorthand.svg" alt="" width="96" align="right">

# Shorthand

A text expander for any program. Type a short abbreviation and get the whole text, with dates, names and choices filled in.

[Manual](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/blob/main/docs/MANUAL.md) · [kuiperbelt.dev/shorthand](https://kuiperbelt.dev/shorthand/) · [What's new](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/blob/main/CHANGELOG.md)

![A list of snippets, and one of them open](https://raw.githubusercontent.com/kuiperbelt-dev/cosmic-ext-shorthand/main/docs/images/main.png)

Type `;addr` and your address is there. You choose the abbreviations.

## Install

For the COSMIC desktop on Pop!_OS, Ubuntu 24.04 or newer, Debian 13, and Fedora 44 and 45, on 64-bit Intel and AMD processors.

On Pop!_OS, Ubuntu and Debian, add my package source once, and you get updates with the rest of your system:

```sh
wget https://apt.kuiperbelt.dev/kuiperbelt-archive.deb
sudo apt install ./kuiperbelt-archive.deb
sudo apt update
sudo apt install cosmic-ext-shorthand
```

After that all my apps are in COSMIC Store too.

On Fedora:

```sh
sudo curl -Lo /etc/yum.repos.d/kuiperbelt.repo \
  https://dnf.kuiperbelt.dev/kuiperbelt.repo
sudo dnf install cosmic-ext-shorthand
```

To install without the package source, download the `.deb` from the [releases page](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/releases), open a terminal in that folder and run `sudo apt install ./cosmic-ext-shorthand_*_amd64.deb`. The Fedora `.rpm` is on the same page.

If you use [Prattle](https://github.com/kuiperbelt-dev/cosmic-ext-prattle), you need version 0.2.4 or newer of it.

## First steps

Click **New**, write an abbreviation such as `;addr`, and the text it stands for. Now type `;addr` in any other program.

Start your abbreviations with `;` and they work at the last letter. One that begins with a letter, such as `omw`, waits for the space, the punctuation or Enter after it, so it doesn't go off inside a word.

Press **Backspace** right after a snippet goes in, and you get your abbreviation back.

**Insert** puts more than plain text into a snippet:

| Insert | What you get |
|---|---|
| Date | Today, or some days, weeks or months earlier or later |
| Time | The time it is |
| Clipboard | What you copied last |
| Another snippet | Its text, such as your signature |
| Blank to fill in | A small window asks for it first |
| Choice | The same window lets you pick one of your words |
| Cursor position | You go on typing there |

Click **Set up** to search all your snippets from any program with **Super+Shift+;**.

**File > Export…** and **Import…** take your snippets to another computer, or give some to a colleague.

## Known limits

- Password fields get nothing.
- In terminals, and in programs that may have one, such as VS Code, the lines of a snippet are joined into one.
- Some older programs don't tell the desktop where you're typing. Snippets expand in them only if they are terminals or code editors.
- It can't run beside another input method, such as the one for Chinese or Japanese. The window says so.
- English only.

## Privacy and files

While a snippet is on, every key you press is checked for abbreviations, even with the window closed. A switch in the settings turns that off. Nothing you type is saved, and Shorthand never uses the network.

| Where | What |
|---|---|
| `~/.local/share/cosmic-ext-shorthand/snippets.json` | Your snippets |
| `~/.config/cosmic/dev.kuiperbelt.Shorthand/` | Settings |
| `~/.local/state/cosmic-ext-shorthand/recent` | Which snippets you chose last in the search, as numbers |

## Build it yourself

You need a current stable [Rust](https://rustup.rs) and these packages:

```sh
sudo apt install build-essential just pkg-config libxkbcommon-dev
git clone https://github.com/kuiperbelt-dev/cosmic-ext-shorthand
cd cosmic-ext-shorthand
just build-release
sudo just install
```

## Feedback and contributing

My apps don't phone home, so I only know what you tell me. What broke, what's missing, what gets on your nerves? [Send feedback](https://kuiperbelt.dev/feedback/) or open an [issue](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/issues). Tell me if you like something, too.

If you like to tinker, it's all here. Take Shorthand apart, build your own version, send me a pull request. [docs/DESIGN.md](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/blob/main/docs/DESIGN.md) explains how it works inside.

## License

[GPL-3.0-or-later](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/blob/main/LICENSE). The package includes some GPL-3.0-only code from COSMIC, so the package as a whole is GPL-3.0. [THIRD-PARTY-LICENSES.md](https://github.com/kuiperbelt-dev/cosmic-ext-shorthand/blob/main/THIRD-PARTY-LICENSES.md) lists everything built into it.

COSMIC is a trademark of System76, Inc. Shorthand is an independent project and is not affiliated with or endorsed by System76.

This project was written with substantial help from AI coding tools, and reviewed and tested by a human.
