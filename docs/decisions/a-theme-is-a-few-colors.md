# A theme is a few colors over two whole looks

Holds since 7 December 2026, in 1.x, on the phone and in 2.0.

**What was decided.** The owner asked to "add full support for interface customization, be it theme (and colors), font, font size, etc". How it is
built was an agent's choice. The stylesheet holds two looks whole, Graphite and Paper. A theme names an accent, a background and a text color, and up
to nineteen more if it wants, seventeen of them in 1.x. Everything else is worked out from these, in the proportions the two looks have. What 2.0 and
the phone begin with since 2.0.6, [Leaf](green-look-and-wing.md), is such a theme, so changing what the app begins with changes no stylesheet.

**Why.**

- A color added to the app later is there in every theme, also in one that somebody made themselves.
- Changing one color never asks for thirty others.
- **Text stays readable whatever is picked,** since what is worked out is held to a contrast. No choice can hide the controls that take it back.

**What was left out.** Reading the theme files of other editors. How dense the window is and whether anything moves came with 2.0, whose design has
them.

**What follows.**

- What tells something apart from others is no theme's: accounts, models and providers have the same colors everywhere, and so have the parts of the
  time and cost reports. A theme can name two of those, the model's time and that of its commands, since 31 December 2026: their bar stands above
  the message box all the time, and its blue did not go with [a green look](green-look-and-wing.md).
- A picked color can give way to a readable one. 1.x says so in its picker.
- A built-in theme never changes. What a user changes in one is theirs.
- Each device has a look of its own, which goes to another one as text. Never confirmed by the owner, and neither are the 22 themes from before
  Leaf and the six fonts beside Geist.
