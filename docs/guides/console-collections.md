# Writing a collection for the Console Runner

A collection is a text file with commands and make-believe answers. The
Console Runner types the commands and shows the answers. **It is only a show:
nothing in the file is ever run, sent or looked up.**

## Start

1. Select a Console Runner on the Desktop page in Settings.
2. Under **Plays**, click **New from Template**. A file with every kind of
   step in it is written to `ZenithDeskletData/consoles/`, opened in Notepad,
   and played by that widget.
3. Change it and save. What you saved is played from the next round on, or at
   once with **Restart** in the widget's right-click menu.

Any `.toml` file you put in that folder is in the list, under My Collections.
If there is a mistake, Settings shows it with its line.

To play several, set **Plays** to A List: choose Built-in, My Collections or
Both, switch off what you don't want, and move the rest up or down. They are
played in sequence or at random, each once a round; **Mode** says how many
rounds. A new file of yours joins the end of the list by itself.

## The top of the file

```toml
format      = 1
name        = "My Collection"
description = "What the list in Settings says about it"
user        = "neo"
host        = "relay.example"
prompt      = "{user}@{host}:~$ "
```

`format` and `name` are needed; the rest can be left out.

## Steps

```toml
[[step]]
run    = "scan --fast {ip}"
answer = [
    "Looking at {ip}...",
    { progress = "Ports", seconds = 3 },
    { text = "22/tcp open", color = "good" },
]
```

| In a step | |
|---|---|
| `run` | The command that is typed |
| `answer` | What comes back: a list, or one text of several lines (`"""`) |
| `wait` | Seconds before the answer, in place of Answer Delay |
| `joined = true` | Stays behind the step before it when Order is Shuffled |

| In an answer | |
|---|---|
| `"a line"` | A plain line |
| `{ text = "…", color = "good" }` | A coloured one: `plain`, `good`, `warn`, `bad`, `dim`, `accent` |
| `{ progress = "Ports", seconds = 3 }` | A bar that fills |
| `{ spinner = "Asking", seconds = 2, done = "ok" }` | A turning sign, then a word |
| `{ counter = "Left", from = 90, to = 0, seconds = 3 }` | A number that runs up or down |
| `{ hex = 6 }` | So many lines of a hex dump |
| `{ table = [["Name", "State"], ["a", "up"]] }` | Rows of cells, lined up |
| `{ rain = 3 }` | Falling signs for so many seconds |
| `{ banner = "ACCESS GRANTED", color = "good" }` | Words in a box |
| `{ language = "rust", code = """…""" }` | Lines in the Code Scroller's colours |
| `{ wait = 0.5 }` | Seconds in which nothing happens |

## What is made up anew each round

`{user}` and `{host}` are the ones at the top. `{ip}`, `{name}`, `{port}`,
`{number:4}` and `{hex:8}` are made up; `{time}` and `{date}` are when the
round starts. The same one is the same all through a round. For a second one
write `{ip:2}`, `{name:2}` or `{hex:8:2}`. A brace is `{{`. In `code`, braces
that are none of these stay as they are.

## Limits

256 KB a file, 200 steps, 200 lines an answer, 5,000 lines a round, 500
characters a line, 60 seconds for anything that takes time, 100 files.

Sharing a skin with its layout takes your collection with it when one of its
widgets plays it. Use made-up names and addresses: those that end in
`.example`, and 192.0.2.x, 198.51.100.x and 203.0.113.x, belong to nobody.
