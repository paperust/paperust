# Extended FABs

- Source: https://m3.material.io/components/extended-fab
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/94487cf5-eb79-43b1-b6b1-470512cfcc88.json
- Page updated (per site data): 2026-07-27T13:55:35.429Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use for the most common or important action on a screen
- Three variants: small, medium, and large
- Use instead of FAB when label text is needed to understand action

> [image: 3 extended fab sizes.]
> 1. Small extended FAB
> 2. Medium extended FAB
> 3. Large extended FAB

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/65e10af8626a2059 - token table not captured]

#### M3 Expressive update

**May 2025**

The extended FAB now has three sizes: small, medium, and large, each with updated type styles. These align with the FAB sizes for an easier transition between FABs. The baseline extended FAB is no longer recommended and should be replaced with the small extended FAB. Surface and FABs are also no longer recommended. More on M3 Expressive (https://m3.material.io/blog/building-with-m3-expressive)

Variants and naming:

- Added new sizes

  - Small: 56dp
  - Medium: 80dp
  - Large: 96dp

- No longer recommended

  - Baseline extended FAB (56dp)
  - Surface extended FAB

Updates:

- Adjusted typography to be larger

> [image: The baseline extended FAB and the small, medium, and large extended FABs from the expressive update.]
> The baseline extended FAB is replaced with a set of small, medium, and large extended FABs with new typography

#### Differences from M2

- Color: New color mappings and compatibility with dynamic color
- Layout: Extended FAB is the same height as the FAB
- Shape: Boxier style with smaller corner radius

> [image: Diagram comparing the M2 FAB and extended FAB.]
> M2: Extended FABs are pill-shaped and have a different height and elevation

> [image: Diagram comparing the M3 FAB and extended FAB.]
> M3: Extended FABs share the same height, boxier shape, and simpler elevation model as FABs

## Specs

#### Variants

> [image: 3 variants of extended FABs.]
> 1. Small extended FAB
> 2. Medium extended FAB
> 3. Large extended FAB

##### Baseline variants

The baseline extended FAB is no longer recommended in the M3 expressive update. Use a small extended FAB; the type style was updated from **label large** to **title medium**, and the inner padding was reduced. View baseline extended FAB specs (https://m3.material.io/m3/pages/extended-fab/specs#01e114e6-8c3d-4d39-9376-65aa5c10e01b)

> [image: 1 baseline extended FAB.]
> 1. Extended FAB

| Variant | M3 | M3 Expressive |
|---|---|---|
| Small extended FAB | -- | Available |
| Medium extended FAB | -- | Available |
| Large extended FAB | -- | Available |
| Extended FAB (baseline) | Available | Not recommended. Use **small extended FAB.** |

#### Tokens & specs

Use the table's menu to select a token set. Extended FAB tokens are organized by size and color.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/36500f77b86d20a5 - token table not captured]

#### Anatomy

> [image: 3 elements of extended FABs.]
> 1. Container
> 2. Label text
> 3. Icon

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview/)

##### Color styles

Extended FABs can use several combinations of **color** and **on color** styles, such as **primary** and **on primary**. The following color mappings provide the same level of contrast and functionality, so choose a color mapping based on visual preference.

> [image: 6 extended FAB color styles.]
> Extended FAB color roles used for light and dark schemes:
> 
> 1. Primary container & on primary container (default)
> 2. Secondary container & on secondary container
> 3. Tertiary container & on tertiary container
> 4. Primary & on primary
> 5. Secondary & on secondary
> 6. Tertiary & on tertiary

##### Baseline color styles

Extended FABs should no longer use surface color styles. They’re still available, but not recommended.

> [image: 1 baseline extended FAB color style.]
> 1. Surface container FAB

#### States

States are visual representations used to communicate the status of a component or interactive element. Learn more about interaction states (https://m3.material.io/m3/pages/interaction-states/overview)

When using a non-default color mapping for extended FABs, make sure the state layer color is the same as the icon color. For example, the state layer color for primary mapping should be md.sys.color.primary.

> [image: 4 states of extended FABs.]
> 1. Enabled 
> 2. Hovered - elevation 4
> 3. Focused 
> 4. Pressed

#### Measurements

> [image: Extended FAB padding and size measurements.]
> Size and padding measurements of the small, medium, and large extended FABs

> [image: Extended FAB margin measurements.]
> Extended FABs should have margins of 16dp

#### Baseline extended FAB

> [image: 3 elements of baseline extended FAB.]
> 1. Container
> 2. Label text
> 3. Icon

##### Baseline configurations

> [image: Baseline extended FAB with icon.]
> With icon

> [image: Baseline extended FAB without icon.]
> Without icon

##### Baseline tokens

Use the table's menu to select a token set. The baseline extended FAB token sets are organized by common tokens, then by surface and branded color styles. Other color styles like primary, secondary, and tertiary are still used by the latest extended FABs.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/36500f77b86d20a5 - token table not captured]

##### Baseline colors

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview/)

> [image: 3 baseline extended FAB color roles.]
> Extended FAB color roles used for light and dark schemes:
> 
> 1. Primary container + shadow
> 2. On primary container
> 3. On primary container

###### Additional color mappings

Extended FABs can use other combinations of container and icon colors. The color mappings below provide the same legibility and functionality as the default, so the color mapping you use depends on style alone.

> [image: 3 deprecated extended FABs with different container and icon colors.]
> Extended FABs can use different combinations of container and icon colors

##### Baseline states

States are visual representations used to communicate the status of a component or interactive element. Learn more about interaction states (https://m3.material.io/m3/pages/interaction-states)

> [image: 4 states of baseline extended FAB.]
> 1. Enabled 
> 2. Hovered 
> 3. Focused 
> 4. Pressed

##### Baseline measurements

> [image: Margins of baseline extended FAB.]
> Extended FABs have a padding of 16dp

> [image: Size of baseline extended FAB while on screen.]
> Extended FAB height, width, and icon size

| Attribute | Value |
|---|---|
| Container height | 56dp |
| Container width | Dynamic, 80dp min |
| Container shape | 16dp corner radius |
| Icon size | 24dp |
| Padding | 16dp |

## Guidelines

> [image: Vibrant extended FAB on an email screen.]
> Extended FABs are more prominent than regular FABs

#### Usage

Use an extended FAB on screens with long, scrolling views that require persistent access to an action, such as a checkout screen. 

Use it when label text helps understand the main action, or to add further emphasis to the button.

> [image: A centered extended FAB is used to check out in a shopping app.]
> Extended FABs ensure the main action is visible at all times

> [image: Extended FAB on an article with lots of body content to publish that article.]
> Use an extended FAB to provide constant access to a primary action above long-scrolling surface content

> [image: Extended FAB on a task list to create a new task.]
> Use an extended FAB to emphasize a page’s primary action

##### Additional emphasis

The extended FAB can provide more emphasis and clarity to a product’s primary action. 

Since it has room for both a text label and icon, the extended FAB can be effective where an icon alone is ambiguous. However, the relationship between an extended FAB's icon and label should be clear.

> [image: Extended FAB labeled “find flights” with an airplane icon, which would be unclear on its own.]
> An extended FAB can be effective where an icon alone is too vague

Like the regular FAB, only one extended FAB should be used per screen. 

Multiple FABs compete for attention. 

If additional high-level actions are required, consider adding more buttons elsewhere on the page.

> [image: An extended FAB used on a screen.]
> **Do:** Only show one prominent action at a time with the extended FAB

> [image: 2 extended FABs used on 1 screen.]
> **Don't:** Don’t use multiple extended FABs in one screen as it disrupts visual hierarchy

The extended FAB shouldn't be used as an option in a set of actions. 

Instead, use filled buttons for a similar level of emphasis.

> [image: Filled button labeled “finish setup” next to a “back” button.]
> **Do:** Use a button with appropriate styling to emphasize it in a group of buttons

> [image: Extended FAB labeled “finish setup” next to a “back” button.]
> **Don't:** Don’t use the extended FAB to convey an option in a set of actions

##### Choosing a size

There are three variants of extended FABs: small, medium, and large.

Choose an appropriately-sized extended FAB to add the right amount of emphasis for an action. 

In compact windows with one prominent action, the large extended FAB can be appropriate.

In larger breakpoints, use a medium or large extended FAB.

> [image: 1 large, 1 medium, and 1 small extended FAB on 3 different screen sizes.]
> There are three sizes of extended FABs

#### Anatomy

> [image: 3 extended FAB elements.]
> 1. Container 
> 2. Label text 
> 3. Icon (optional)

##### Container

The extended FAB container is a rounded rectangle that hugs its contents. 

The extended FAB grows and shrinks with text length.

> [image: Fixed-width extended FAB, centered, ignoring layout grid.]
> The extended FAB container hugs the icon and text

##### Icon (optional)

An extended FAB's icon should intuitively represent its action.

> [image: Extended FAB without an icon, labeled “Save draft”.]
> **Do:** Unlike standard FABs, extended FABs don't require an icon

> [image: Extended FAB with icon only, with no label text.]
> **Don't:** An extended FAB can't have an icon without a text label

##### Label text

The extended FAB’s label should clearly describe its action.

Use 1–2 words at most. Keep in mind that localization may increase the amount of characters and width of the extended FAB.

> [image: Extended FAB with short text “Save”.]
> **Do:** Shorten the text as much as needed. Include an icon for additional context.

> [image: Extended FAB with wrapping text “Save draft in folder”.]
> **Don't:** Avoid wrapping or truncating text

#### Placement

> [image: Extended FAB placed above navigation bar.]
> **Do:** Place the extended FAB above the rest of the UI, off of elements like app bars

> [image: Extended FAB overlaid on a docked toolbar.]
> **Don't:** Don’t place the extended FAB on top of toolbars. It disrupts the consistency of the elevation and surface layers.

> [image: Extended FAB below an app bar at the top of a mobile screen.]
> **Don't:** Don’t place the extended FAB in the upper half of a mobile screen, as it disrupts the reading of the UI

> [image: An extended FAB labeled "Confirm" on a dialog to "Confirm your location".]
> **Don't:** Don’t place extended FABs on cards or inside other containers

Avoid putting other floating components, like the floating toolbar, on screen with the extended FAB.

> [image: The extended FAB is next to a floating toolbar.]
> **Don't:** Floating toolbars can be paired with FABs, but not extended FABs

#### Responsive layout

The FAB and extended FAB can transform into each other depending on available space and layout. 

In a collapsed navigation rail, a FAB would be used. When the rail is expanded, the FAB can transform into an extended FAB.

> [image: Example of extended FAB transforming into standard FAB.]
> When space is limited, an extended FAB can transform into a FAB

##### Right-to-left languages

Extended FABs should mirror their elements in right-to-left (RTL) languages.

> [image: Extended FAB in a left-to-right language placed at the bottom right of a screen. The icon is to the left of the text.]
> Icons should be placed to the left of labels for left-to-right (LTR) languages

> [image: Extended FAB in a right-to-left language placed at the bottom left of a screen. The icon is to the right of the text.]
> Icons should be placed to the right of labels for RTL languages

##### Breakpoints

In compact and medium breakpoints, the extended FAB should be placed at the bottom of the screen, either center-aligned or aligned to the trailing edge of the window.

> [image: Extended FAB center-aligned on a mobile screen.]
> The extended FAB can be center-aligned

> [image: Extended FAB right-aligned on a mobile screen.]
> The extended FAB can be aligned to the trailing edge of the window

In expanded and larger breakpoints, the extended FAB should appear either:

- At the bottom right edge of the window, in both LTR and RTL languages
- Within the navigation rail

> [image: Extended FAB at bottom right of screen.]
> The extended FAB can be right-aligned in both LTR and RTL languages

> [image: Extended FAB in navigation drawer.]
> The extended FAB can be at the top of the expanded navigation rail

#### Behavior

##### Appearing

The extended FAB surface expands when appearing on screen using an enter and exit (https://m3.material.io/m3/pages/motion-transitions/transition-patterns#e1c2a650-d7a4-4a6d-9025-e6b7845291ed) transition pattern.

> [video: Extended FAB appearing on screen.]
> An extended FAB expands when appearing on screen

##### Expanding

The extended FAB can expand and adapt to any shape using a container transform (https://m3.material.io/m3/pages/motion-transitions/transition-patterns) transition pattern. 

This includes a surface that is part of the app structure, or a surface that spans the entire screen.

> [video: Extended FAB adapting to various shapes.]
> An extended FAB can expand and adapt to any shape

##### Transforming

The extended FAB can transform into a FAB on scroll to temporarily take up less space on screen.

> [video: Extended FAB transforming into a FAB when the page is scrolled.]
> An extended FAB can transform into a FAB

##### Scrolling

The extended FAB can transform into a FAB when scrolling down, and back to an extended FAB when scrolling up.

> [video: Extended FAB transforming while scrolling.]
> An extended FAB collapses and expands when scrolling

When the FAB switches to an extended FAB, the following transitions occur:

- The FAB shape changes
- FAB icon moves to the left
- FAB text label fades in

> [video: FAB transforming into extended FAB.]
> FAB switches to an extended FAB

## Accessibility

#### Use cases

People should be able to do the following using assistive technology:

- Navigate to and activate the extended FAB

#### Interaction & style

To make it easier for users of screen readers to reach a primary action such as an extended FAB, consider placing the action in the upper left region of large web screens, like in an expanded navigation rail.

In smaller windows, the best place for the extended FAB is the lower right corner of a screen.

> [image: On a large screen, the Compose FAB is placed on the upper left region in an email app with the expanded window on the right.]
> Extended FABs can be placed in the expanded navigation rail

> [image: In a compact window, the Compose FAB is placed on the lower right region in an email app.]
> **Do:** Place extended FABs in an easy-to-reach place that doesn’t obstruct other actions

> [image: In a compact window, the Compose FAB is overlapping other buttons in an email app.]
> **Don't:** Don’t place extended FABs over another actionable element

#### Initial focus

Ensure the extended FAB is prioritized in the overall focus order to create an efficient experience for people who navigate UIs with assistive tech. 

On mobile, the focus order may start with the app bar, move to the navigation bar, and then skip past any other content on the page to land on the extended FAB.

When using an extended FAB, both the visible label and icon should be treated as one focusable element. The extended FAB doesn’t need a tooltip because it already has a visible label.

> [image: A focused extended FAB in the lower right region of a mobile screen.]
> **Do:** Ensure extended FABs get focus when navigating with assistive technology

> [image: A focused extended FAB with a tooltip matching the text label.]
> **Don't:** Tooltips aren’t required since the extended FAB has label text

#### Keyboard navigation

| Keys | Actions |
|---|---|
| **Tab** | Moves focus to the extended FAB |
| **Space **or **Enter** | Activates the extended FAB |

#### Labeling elements

To ensure the action is clear, use consistent icons and text labels, such as a **Compos****e **icon with a **Compose** text label. 

The icon and text label combination should have one distinct purpose.

The accessibility label must include the same first word as the visible label. For example, if the visible button is **Create**, then the accessibility label might say **Create a new invite**.

> [image: Accessibility labels of an extended FAB.]
> The accessibility label reads **Compose **to match the extended FAB's displayed label

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.36500f77b86d20a5.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Extended FAB - Color - Primary (`md.comp.extended-fab.primary`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.primary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary.container.height` | 56dp |  |
| `md.comp.extended-fab.primary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.primary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.extended-fab.primary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.extended-fab.primary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.primary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.primary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.primary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.primary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.primary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.primary.icon.size` | 24dp |  |
| `md.comp.extended-fab.primary.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.extended-fab.primary.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.extended-fab.primary.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.extended-fab.primary.label-text.font` |
| `md.comp.extended-fab.primary.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.extended-fab.primary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.primary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.primary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.extended-fab.primary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.primary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Secondary (`md.comp.extended-fab.secondary`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.secondary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary.container.height` | 56dp |  |
| `md.comp.extended-fab.secondary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.secondary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.extended-fab.secondary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.extended-fab.secondary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.secondary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.secondary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.secondary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.secondary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.secondary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.secondary.icon.size` | 24dp |  |
| `md.comp.extended-fab.secondary.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.extended-fab.secondary.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.extended-fab.secondary.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.extended-fab.secondary.label-text.font` |
| `md.comp.extended-fab.secondary.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.extended-fab.secondary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.secondary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.secondary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.extended-fab.secondary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.secondary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Tertiary (`md.comp.extended-fab.tertiary`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.tertiary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary.container.height` | 56dp |  |
| `md.comp.extended-fab.tertiary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.tertiary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.extended-fab.tertiary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.extended-fab.tertiary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.tertiary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.tertiary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.tertiary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.tertiary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.tertiary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.tertiary.icon.size` | 24dp |  |
| `md.comp.extended-fab.tertiary.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.extended-fab.tertiary.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.extended-fab.tertiary.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.extended-fab.tertiary.label-text.font` |
| `md.comp.extended-fab.tertiary.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.extended-fab.tertiary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.tertiary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.tertiary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.extended-fab.tertiary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.tertiary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Tonal primary (`md.comp.extended-fab.primary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.primary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.primary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.primary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.primary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.primary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Tonal secondary (`md.comp.extended-fab.secondary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.secondary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.secondary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.secondary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.secondary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.secondary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Tonal tertiary (`md.comp.extended-fab.tertiary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.tertiary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.tertiary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.tertiary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.tertiary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.tertiary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Size - Large (`md.comp.extended-fab.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.large.container.height` | 96dp |  |
| `md.comp.extended-fab.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.extended-fab.large.icon-label-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.extended-fab.large.icon.size` | 36dp |  |
| `md.comp.extended-fab.large.label-text` | type 24sp/32sp w500 / type 24sp/32sp w400 / type 24sp/32sp w700 | `md.sys.typescale.headline-small` |
| `md.comp.extended-fab.large.leading-space` | 28dp |  |
| `md.comp.extended-fab.large.trailing-space` | 28dp |  |

### Extended FAB - Size - Medium (`md.comp.extended-fab.medium`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.medium.container.height` | 80dp |  |
| `md.comp.extended-fab.medium.container.shape` | corner 20dp | `md.sys.shape.corner.large-increased` |
| `md.comp.extended-fab.medium.icon-label-space` | 12dp | `md.sys.measurement.space150` |
| `md.comp.extended-fab.medium.icon.size` | 28dp |  |
| `md.comp.extended-fab.medium.label-text` | type 22sp/28sp w500 / type 22sp/28sp w400 / type 22sp/28sp w700 | `md.sys.typescale.title-large` |
| `md.comp.extended-fab.medium.leading-space` | 26dp |  |
| `md.comp.extended-fab.medium.trailing-space` | 26dp |  |

### Extended FAB - Size - Small (`md.comp.extended-fab.small`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.small.container.height` | 56dp |  |
| `md.comp.extended-fab.small.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.small.icon-label-space` | 8dp | `md.sys.measurement.space100` |
| `md.comp.extended-fab.small.icon.size` | 24dp |  |
| `md.comp.extended-fab.small.label-text` | type 16sp/24sp w700 / type 16sp/24sp w500 | `md.sys.typescale.title-medium` |
| `md.comp.extended-fab.small.leading-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.extended-fab.small.trailing-space` | 16dp | `md.sys.measurement.space200` |

### Extended FAB - Size - Baseline (`md.comp.extended-fab`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.container.height` | 56dp |  |
| `md.comp.extended-fab.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.icon-label-space` | 12dp | `md.sys.measurement.space150` |
| `md.comp.extended-fab.icon.size` | 24dp |  |
| `md.comp.extended-fab.label-text` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.sys.typescale.label-large` |
| `md.comp.extended-fab.leading-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.extended-fab.trailing-space` | 20dp | `md.sys.measurement.space250` |

### Extended FAB - Color - Surface (`md.comp.extended-fab.surface`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.surface.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.surface.container.height` | 56dp |  |
| `md.comp.extended-fab.surface.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.surface.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.surface.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.extended-fab.surface.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.extended-fab.surface.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.surface.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.surface.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.surface.icon.size` | 24dp |  |
| `md.comp.extended-fab.surface.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.extended-fab.surface.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.extended-fab.surface.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.extended-fab.surface.label-text.font` |
| `md.comp.extended-fab.surface.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.extended-fab.surface.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.surface.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.surface.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.extended-fab.surface.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.surface.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.surface.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### Extended FAB - Color - Branded (`md.comp.extended-fab.branded`)

| Token | Value | References |
|---|---|---|
| `md.comp.extended-fab.branded.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.branded.container.height` | 56dp |  |
| `md.comp.extended-fab.branded.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.extended-fab.branded.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.branded.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.extended-fab.branded.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.extended-fab.branded.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.extended-fab.branded.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.extended-fab.branded.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.extended-fab.branded.icon.size` | 36dp |  |
| `md.comp.extended-fab.branded.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.extended-fab.branded.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.extended-fab.branded.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.extended-fab.branded.label-text.font` |
| `md.comp.extended-fab.branded.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.extended-fab.branded.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.branded.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.branded.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.extended-fab.branded.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.extended-fab.branded.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.extended-fab.branded.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

