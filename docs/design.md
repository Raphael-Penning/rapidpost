# RapidPost design tokens

The UI is a minimal dark "Swiss" style for developer tools: dense layout, clear hierarchy,
one brand accent. All tokens are defined in `src/app/style.rs`; `src/app/view.rs` refers to
them by name and contains no raw colour values.

## Colour

| Token | Hex / value | Use |
| --- | --- | --- |
| `BG_APP` | `#0F1115` | App background, tab strip, code and response frames |
| `BG_SIDEBAR` | `#14171C` | Sidebar, top bar, status bar |
| `BG_PANEL` | `#181B21` | Request and response panel, active request tab, dialog cards |
| `BG_RAISED` | `#1E2229` | Inputs, dropdowns, segmented-control track, request group |
| `BG_HOVER` | `#252A33` | Hover surface of rows, tabs and ghost buttons |
| `BG_SELECTED` | `#2A303A` | Selected row, pressed state, selected segment |
| `BORDER_SUBTLE` | `#2A2F38` | Default borders and dividers |
| `BORDER_STRONG` | `#3A404B` | Hovered borders, unchecked checkboxes |
| `TEXT_PRIMARY` | `#E6E8EC` | Body and value text |
| `TEXT_SECONDARY` | `#A3ABB8` | Secondary labels, inactive tabs |
| `TEXT_MUTED` | `#8790A0` | Helper text, section labels (11px and up only, never body copy) |
| `TEXT_ON_ACCENT` | `#1A0E05` | Text on the orange accent |
| `ACCENT` | `#FF7A1A` | Brand, primary buttons, focus ring, active indicators |
| `ACCENT_HOVER` | `#FF8F3D` | Primary button hover |
| `ACCENT_PRESSED` | `#E86A0C` | Primary button pressed |
| `ACCENT_SUBTLE` | `rgba(255,122,26,0.14)` | Text selection |
| `SUCCESS` | `#3FB950` | 2xx status, GET |
| `INFO` | `#58A6FF` | 3xx status, PUT |
| `WARNING` | `#E3B341` | 4xx status, unresolved variables |
| `DANGER` | `#F85149` | 5xx status, DELETE, errors, Cancel |
| `PURPLE` | `#B07CFF` | PATCH |
| `METHOD_POST` | `#F0A030` | POST (amber, so it never reads as the accent) |
| `SCRIM` | `rgba(0,0,0,0.6)` | Dialog backdrop |

HEAD and OPTIONS use `TEXT_MUTED`. Status pills use the semantic colour at 18% alpha as the
background with the full colour as text. Error cards use the danger colour at 10% alpha with
a 45% alpha border.

The brand icon gradient (`#FF8A28` to `#E2400C`) is kept for the app icon only and is not used
in the UI.

## Spacing, radii, sizes

- Spacing scale: 4, 8, 12, 16, 24 (`SP_1`, `SP_2`, `SP_3`, `SP_4`, `SP_6`).
- Radii: 4 for inputs, pills, key caps and rows (`RADIUS_SM`); 6 for buttons, segments and
  popups (`RADIUS_MD`); 8 for cards, dialogs and code frames (`RADIUS_LG`).
- Fixed heights: tree and history rows 28px, request bar controls 36px, status bar 24px.
- Sidebar width 280px; selection bar 2px.

## Typography

| Size | Use |
| --- | --- |
| 11 | Badges, method labels, uppercase section labels (`KEY`, `VALUE`, `COLLECTIONS`) |
| 12 | Secondary text, status bar, sub-labels, helper text |
| 13 | Body (default), tree labels, buttons |
| 14 | Inputs and the URL bar |
| 16 | Dialog and section titles (semibold) |
| 18 | Brand mark (bold, accent) |

Monospace (`Font::MONOSPACE`) is used for the URL input, key/value values, raw body editor,
response body, code snippets, header values and method badges.

## Components

- **Top bar**: accent brand mark, `ENV` label with environment picker, Import and Export as
  secondary (ghost with border) buttons. A 1px subtle divider sits below.
- **Sidebar**: segmented control for Collections, History and Environments. Uppercase section
  label, ghost toolbar buttons, full-width tree rows. Selected rows get `BG_SELECTED` and a
  2px accent bar on the left. Method badges are fixed-width monospace text in method colours.
  Folder chevrons are `▸` (collapsed) and `▾` (open). History rows show method, truncated URL,
  relative time and status. Empty states use centred muted text with one primary button.
- **Request tabs**: browser style. Inactive tabs are transparent with secondary text and a
  hover surface. The active tab takes the panel surface with a 2px accent bottom indicator and
  primary text. The method is shown in its colour, the dirty dot `•` is accent, close `×` is
  muted and brightens on hover. `+` is a ghost button.
- **Request bar**: one raised, rounded group holding the method picker (method-coloured text)
  and the URL input, followed by Send (primary, bold, dark text), Save and Code (secondary).
  While sending, Send is replaced by a muted "Sending…" label and a danger-outline Cancel.
- **Sub-tabs** (Params, Authorization, Headers, Body; response Body, Headers): underline style.
  Active tabs have primary text and a 2px accent underline. Enabled-row counts are muted, for
  example "Headers 3".
- **Segmented controls** for auth type, body type, Pretty/Raw and API key placement.
- **Key/value grids**: table with `KEY` and `VALUE` header labels, 1px row dividers, borderless
  cells that gain a raised background on hover and an accent border on focus, accent checkboxes,
  and a muted delete `×` that turns danger on hover.
- **Body and response frames**: inset cards with a subtle border, 12px padding and monospace text.
- **Response strip**: status pill, then `Time` and `Size` as muted labels with primary values,
  then Copy body. Error state: danger-tinted card with a title and message. Empty state: muted
  text with the `⌘↩` key cap.
- **Dialogs** (Import, Export, Save, Code): scrim `SCRIM`, panel card with an 8px radius and a
  soft shadow, 16px semibold title, footer buttons right-aligned with the primary action last.
- **Status bar**: 24px, sidebar surface, 12px muted text.

## States

- Every button has Active, Hovered, Pressed and Disabled styles. Disabled uses reduced alpha.
- Text inputs show an accent border on focus and a strong border on hover.
- No emoji are used. Symbols are plain Unicode: `▸ ▾ × • … ⌘ ↩`.

## Where the code lives

- `src/app/style.rs`: all tokens and widget style functions.
- `src/app/view.rs`: widget tree. Uses only tokens and style functions.
