# Lens dashboard UI workflow

## Start from the question

- Read the affected workflow in [BUSINESS.md](../BUSINESS.md). Every screen
  answers an operator question with measured counters and labelled
  estimates; keep the Lens invariants (no stored prompts or tool output,
  estimates marked `~`, gaps visible).
- For a new screen or a change to a main interaction, add its question,
  data mapping, states and acceptance to [PROJECT.md](dashboard/PROJECT.md)
  before drawing. Check existing frames and components first.

## Use the system

- Take every value from the [DESIGN.md](dashboard/DESIGN.md) front matter
  through `tokens.css`; run `make design-tokens` after editing it. Add a
  semantic token when a genuine gap appears; never put a raw colour, size,
  radius or font in `components.css`, `lens.js` or a frame.
- Reuse the `lx-*` component for the same role. Keep hover, focus,
  selected and disabled styles with the component.
- Charts follow the Data visualisation section of DESIGN.md: fixed category
  order, one axis, a hover layer, a legend for two or more series. Validate
  any new series colour against both surfaces before adding it.

## Draw and review on the board

- `lens watch` compiles `tokens.css`, `components.css` and `lens.js` into
  the binary, so a change here changes the product. Keep `lens.js` driven by
  the API shape; the board-only `fixture.js` produces the same shape from
  synthetic data. After changing the API, update both and the integration
  test in `tests/cli.rs`.
- One frame per state at 1440px wide. Write `<id>.html` in
  `design/dashboard/`, load `tokens.css`, `components.css`, `fixture.js` and
  `lens.js`, register it in `frames.json` and add its bounds to
  `.opendesign/layout.json`.
- Check the frame in both themes, exercise the interaction it shows and
  run `make check`. Check a product change in `lens watch` on real journals
  too. Screenshot what you claim to have checked.
- A board is a proposal until the operator accepts it. Record accepted
  behavior in `BUSINESS.md` or `business/*`; the board stays the visual
  reference.
