# Material Design 3 references (local copies)

Retrieved 2026-12-15 from m3.material.io. Reference material for the Paperust UI design
([`../../README.md`](../../README.md)); not part of the design itself.

How these were made:

- m3.material.io is a JavaScript app. Each page's text comes from a JSON document at
  `https://m3.material.io/_dsm/content/m3/<site version>/<page id>.json` (site version
  `2026-12-08_15-50-10`; the page-to-id map is in the site's `main.*.js` bundle). Each file here is
  that JSON converted to markdown: every tab of the page (Overview, Specs, Guidelines,
  Accessibility) is a `##` section; images and videos are replaced by their alt text and captions
  (`> [image: ...]`), with Do / Don't / Caution labels kept.
- Component pages end with **Tokens (non-colour values)**: sizes, paddings, type styles, state-layer
  opacities and focus-indicator values resolved from the site's token data module
  (`https://m3.material.io/_dsm/data/dsdb-m3/<site version>/TOKEN_TABLE.<component>.json`).
  Colour tokens are left out (the panel is monochrome); author metadata is dropped.
- `styles-typography.md` ends with the full type scale from
  `.../TYPOGRAPHY.20543ce18892f7d9.json`.
- Files named `foundations-accessibility-*` are the M3 accessibility section (site titles
  "Overview" and "Designing").
- Text is (c) Google / Material Design, kept as a local reference copy. The site changes; the
  `Page updated` column is the timestamp the site data carried on retrieval.
- Some site tables are copied wrongly on the site itself (for example the keyboard table on the
  checkbox page describes chips); they are kept as published.

| File | Page | Source URL | Page updated | Tokens |
|---|---|---|---|---|
| [`components-all-buttons.md`](components-all-buttons.md) | All buttons | https://m3.material.io/components/all-buttons | 2026-11-17 |  |
| [`components-app-bars.md`](components-app-bars.md) | App bars | https://m3.material.io/components/app-bars | 2026-07-24 | yes |
| [`components-badges.md`](components-badges.md) | Badges | https://m3.material.io/components/badges | 2026-07-17 | yes |
| [`components-bottom-sheets.md`](components-bottom-sheets.md) | Bottom sheets | https://m3.material.io/components/bottom-sheets | 2026-12-03 | yes |
| [`components-button-groups.md`](components-button-groups.md) | Button groups | https://m3.material.io/components/button-groups | 2026-09-16 | yes |
| [`components-buttons.md`](components-buttons.md) | Buttons | https://m3.material.io/components/buttons | 2026-12-08 | yes |
| [`components-checkbox.md`](components-checkbox.md) | Checkbox | https://m3.material.io/components/checkbox | 2026-08-12 | yes |
| [`components-chips.md`](components-chips.md) | Chips | https://m3.material.io/components/chips | 2026-12-08 | yes |
| [`components-date-pickers.md`](components-date-pickers.md) | Date pickers | https://m3.material.io/components/date-pickers | 2026-10-22 | yes |
| [`components-dialogs.md`](components-dialogs.md) | Dialogs | https://m3.material.io/components/dialogs | 2026-07-28 | yes |
| [`components-divider.md`](components-divider.md) | Divider | https://m3.material.io/components/divider | 2026-12-03 | yes |
| [`components-extended-fab.md`](components-extended-fab.md) | Extended FABs | https://m3.material.io/components/extended-fab | 2026-07-27 | yes |
| [`components-fab.md`](components-fab.md) | FABs | https://m3.material.io/components/floating-action-button | 2026-12-02 | yes |
| [`components-icon-buttons.md`](components-icon-buttons.md) | Icon buttons | https://m3.material.io/components/icon-buttons | 2026-07-17 | yes |
| [`components-lists.md`](components-lists.md) | Lists | https://m3.material.io/components/lists | 2026-12-08 | yes |
| [`components-loading-indicator.md`](components-loading-indicator.md) | Loading indicator | https://m3.material.io/components/loading-indicator | 2026-07-29 | yes |
| [`components-menus.md`](components-menus.md) | Menus | https://m3.material.io/components/menus | 2026-11-23 | yes |
| [`components-navigation-bar.md`](components-navigation-bar.md) | Navigation bar | https://m3.material.io/components/navigation-bar | 2026-11-23 | yes |
| [`components-navigation-drawer.md`](components-navigation-drawer.md) | Navigation drawer | https://m3.material.io/components/navigation-drawer | 2026-11-23 | yes |
| [`components-navigation-rail.md`](components-navigation-rail.md) | Navigation rail | https://m3.material.io/components/navigation-rail | 2026-07-24 | yes |
| [`components-progress-indicators.md`](components-progress-indicators.md) | Progress indicators | https://m3.material.io/components/progress-indicators | 2026-07-29 | yes |
| [`components-radio-button.md`](components-radio-button.md) | Radio button | https://m3.material.io/components/radio-button | 2026-11-23 | yes |
| [`components-scroll-fields.md`](components-scroll-fields.md) | Scroll fields | https://m3.material.io/components/scroll-fields | 2026-11-17 | yes |
| [`components-search.md`](components-search.md) | Search | https://m3.material.io/components/search | 2026-11-23 | yes |
| [`components-segmented-buttons.md`](components-segmented-buttons.md) | Segmented buttons | https://m3.material.io/components/segmented-buttons | 2026-09-16 | yes |
| [`components-side-sheets.md`](components-side-sheets.md) | Side sheets | https://m3.material.io/components/side-sheets | 2026-07-28 | yes |
| [`components-sliders.md`](components-sliders.md) | Sliders | https://m3.material.io/components/sliders | 2026-07-17 | yes |
| [`components-snackbar.md`](components-snackbar.md) | Snackbar | https://m3.material.io/components/snackbar | 2026-11-23 | yes |
| [`components-split-button.md`](components-split-button.md) | Split buttons | https://m3.material.io/components/split-button | 2026-09-08 | yes |
| [`components-switch.md`](components-switch.md) | Switch | https://m3.material.io/components/switch | 2026-07-17 | yes |
| [`components-tabs.md`](components-tabs.md) | Tabs | https://m3.material.io/components/tabs | 2026-12-02 | yes |
| [`components-time-pickers.md`](components-time-pickers.md) | Time pickers | https://m3.material.io/components/time-pickers | 2026-11-23 | yes |
| [`components-toolbars.md`](components-toolbars.md) | Toolbars | https://m3.material.io/components/toolbars | 2026-07-28 | yes |
| [`components-tooltips.md`](components-tooltips.md) | Tooltips | https://m3.material.io/components/tooltips | 2026-12-03 | yes |
| [`foundations-accessibility-designing.md`](foundations-accessibility-designing.md) | Designing | https://m3.material.io/foundations/designing | 2026-07-17 |  |
| [`foundations-accessibility-overview.md`](foundations-accessibility-overview.md) | Overview | https://m3.material.io/foundations/overview | 2026-07-17 |  |
| [`foundations-building-for-all.md`](foundations-building-for-all.md) | Building for all | https://m3.material.io/foundations/building-for-all | 2026-07-17 |  |
| [`foundations-interaction-gestures.md`](foundations-interaction-gestures.md) | Gestures | https://m3.material.io/foundations/interaction/gestures | 2026-07-17 |  |
| [`foundations-interaction-inputs.md`](foundations-interaction-inputs.md) | Inputs | https://m3.material.io/foundations/interaction/inputs | 2026-12-01 |  |
| [`foundations-interaction-selection.md`](foundations-interaction-selection.md) | Selection | https://m3.material.io/foundations/interaction/selection | 2026-11-30 |  |
| [`foundations-interaction-states.md`](foundations-interaction-states.md) | States | https://m3.material.io/foundations/interaction/states | 2026-07-17 |  |
| [`foundations-layout-breakpoints.md`](foundations-layout-breakpoints.md) | Breakpoints | https://m3.material.io/foundations/layout/breakpoints | 2026-11-23 |  |
| [`foundations-layout-grids-spacing.md`](foundations-layout-grids-spacing.md) | Grids & spacing | https://m3.material.io/foundations/layout/grids-spacing | 2026-07-17 |  |
| [`foundations-layout-overview.md`](foundations-layout-overview.md) | Overview | https://m3.material.io/foundations/layout/layout-overview | 2026-08-18 |  |
| [`foundations-layout-scaffold.md`](foundations-layout-scaffold.md) | Scaffold | https://m3.material.io/foundations/layout/scaffold | 2026-07-17 |  |
| [`foundations-usability.md`](foundations-usability.md) | Usability | https://m3.material.io/foundations/usability | 2026-07-17 |  |
| [`foundations-writing.md`](foundations-writing.md) | Writing and text | https://m3.material.io/foundations/writing | 2026-07-17 |  |
| [`styles-motion-overview.md`](styles-motion-overview.md) | Motion physics system | https://m3.material.io/styles/motion/overview | 2026-07-17 |  |
| [`styles-spacing.md`](styles-spacing.md) | Spacing | https://m3.material.io/styles/spacing | 2026-07-17 |  |
| [`styles-typography.md`](styles-typography.md) | Typography | https://m3.material.io/styles/typography | 2026-11-23 | yes |
