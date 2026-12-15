# FABs

- Source: https://m3.material.io/components/floating-action-button
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/1e52f150-575c-45fa-8f5f-75868c5ab068.json
- Page updated (per site data): 2026-12-02T22:40:17.328Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use a FAB for the most common or important action on a screen
- Make sure the icon in a FAB is clear and understandable
- FABs persist on the screen when content is scrolling
- Three variants: FAB, medium FAB, large FAB

> [image: The 3 sizes of floating action buttons.]
> 1. FAB
> 2. Medium FAB
> 3. Large FAB

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/455af1b95b07ca01 - token table not captured]

#### M3 Expressive update

**May 2025**

The FAB has new sizes to match the extended FAB and more color options. The small FAB is no longer recommended. More on M3 Expressive (https://m3.material.io/blog/building-with-m3-expressive)

Variants and naming:

- Added **medium** FAB size
- **Small** FAB size is no longer recommended
- FAB and large FAB sizes are unchanged
- FAB variants are based on size, not color

Color:

- Added tone color styles: 

  - Primary
  - Secondary
  - Tertiary

- Renamed existing tonal color styles to match their token names: 

  - **Primary** to **Primary container**
  - **Secondary** to **Secondary container**
  - **Tertiary** to **Tertiary container**
  - The values haven't changed

- Surface color FABs  are no longer recommended

> [image: 4 FABs showing the colors available after the expressive update.]
> FABs have updated colors and sizes

#### Differences from M2

> [image: M2 circular FAB with a plus icon.]
> M2: FABs are circles and always have a drop shadow

> [image: M3 rounded corner square FAB with an artist’s palette icon.]
> M3: FABs have a boxier shape, can use dynamic color, and include a new large FAB variation

## Specs

#### Variants

> [image: An icon on the container of a FAB, medium FAB, and large FAB.]
> 1. FAB
> 2. Medium FAB
> 3. Large FAB

##### Baseline variants

The small FAB is still available, but no longer recommended. Jump to baseline specs (https://m3.material.io/m3/pages/fab/specs#cd336045-e97d-4a6d-ac23-f778fa695e3c)

> [image: An icon on the container of a small FAB.]
> 1. Small FAB

| Variant | M3 | M3 Expressive |
|---|---|---|
| FAB | Available | Available |
| Medium FAB | -- | Available |
| Large FAB | Available | Available |
| Small FAB | Available | Not recommended. Use a larger size. |

#### Configurations

In the expressive update, the **primary**, **secondary**, and **tertiary** set colors were renamed to **primary container**, **secondary container**, and **tertiary container **to match the actual color roles used. New primary, secondary, and tertiary color styles were created to match the corresponding color roles. View details in the color styles section (https://m3.material.io/m3/pages/fab/specs#67e71ec7-b520-405a-aa06-2decfa0b92a3)

| Category | Configuration | M3 | M3 Expressive |
|---|---|---|---|
| Color | Primary container, secondary container, tertiary container | Available as primary, secondary, tertiary | Available |
| Primary. secondary, tertiary | -- | Available |  |

#### Tokens & specs

Use the table's menu to select a token set. FAB tokens are organized by size and color. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview/)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/41587918e51cca98 - token table not captured]

#### Anatomy

> [image: 2 elements of the FAB.]
> 1. Container
> 
> 2. Icon

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. In implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens)

##### Color styles

FABs can use several combinations of **color** and **on-color** styles, such as **primary** and **on-primary**. The following color mappings provide the same legibility and functionality, so the color mapping you use depends on style alone.

> [image: 6 FAB color styles in light and dark themes. Each style has 2 color roles, 1 for the container and icon.]
> 1. Primary container & On primary container (default)
> 2. Secondary container & On secondary container
> 3. Tertiary container & On tertiary container
> 4. Primary & On primary
> 5. Secondary & On secondary
> 6. Tertiary & On tertiary

##### Baseline color styles

Surface FAB color styles are still available, but no longer recommended.

> [image: Baseline FAB style in all 3 sizes.]
> 1. Surface FABs

#### States

States are visual representations used to communicate the status of a component or interactive element.

When using a non-default color mapping for FABs, make sure the state layer color is the same as the icon color. For example, the state layer color for the **primary** color style should be md.sys.color.primary.

> [image: 4 states of a FAB shown in light and dark themes.]
> 1. Enabled
> 2. Hovered (8% state layer) - elevation 4
> 3. Focused (10% state layer)
> 4. Pressed (10% state layer)

#### Measurements

##### FAB

> [image: FAB size measurements.]
> FAB size measurements

> [image: FAB padding measurements.]
> FAB padding measurements

##### Medium FAB

> [image: Medium FAB size measurements.]
> Medium FAB size measurements

> [image: Medium FAB padding measurements.]
> Medium FAB padding measurements

##### Large FAB

> [image: Large FAB size measurements.]
> Large FAB size measurements

> [image: Large FAB padding measurements.]
> Large FAB padding measurements

#### Baseline tokens & specs

Use the table's menu to select a token set. This only includes tokens for small and surface FABs, which are both no longer recommended. It doesn't include other colors, or large or regular FABs, since those are still currently used.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/41587918e51cca98 - token table not captured]

## Guidelines

> [image: 3 screens with various FAB sizes.]
> FABs have multiple sizes that scale with the breakpoint

#### Usage

Use a FAB for the most important action on a screen; it appears in front of all other content.

The FAB can be aligned left, center, or right. It can be positioned above the navigation bar, or nested within it.

> [image: A Compose FAB is positioned above a nav bar on a mobile email inbox.]
> FABs can use dynamic color

There are three FAB sizes:

1. FAB
2. Medium FAB (most recommended)
3. Large FAB

Choose the FAB size based on the visual hierarchy of your layout. 

Note: The small FAB is no longer recommended.

> [image: 3 FAB sizes.]
> 1. FAB 
> 2. Medium FAB
> 3. Large FAB

The FAB is the smallest size, and is best used in compact windows where other actions may be present on screen.

The medium FAB is recommended for most situations, and works best in compact and medium windows. Use it for important actions without taking up too much space. 

A large FAB is useful in any breakpoint when the layout calls for a clear and prominent primary action, but is best suited for expanded and larger breakpoints, where its size helps draw attention.

> [image: A medium FAB over an email app UI.]
> Use a medium FAB in most breakpoints

> [image: A large FAB over an email app UI.]
> Use a large FAB when the primary action needs to be prominent

> [image: A photo feed with no FAB.]
> **Do:** FABs are not needed on every screen, such as when images represent primary actions

> [image: A screen with 3 FABs makes it hard to tell what the primary action should be.]
> **Don't:** Don't display multiple FABs on a single screen

A FAB can transform into an extended FAB on larger screens, or it can transition into a FAB menu when selected. Use a FAB menu when there are many kinds of actions relevant to the FAB. 

More on FAB menus (https://m3.material.io/m3/pages/fab-menu)

> [image: A extended FAB saying “Share” with a less popular share icon.]
> Use the extended FAB when label text is necessary

> [image: A FAB menu showing 3 actions related to sharing.]
> Use the FAB menu when there are many kinds of actions relevant to the FAB

#### Actions

A FAB can trigger an action on the current screen, or it can perform an action that creates a new screen.

A FAB promotes an important, constructive action such as:

- Create
- Favorite
- Share
- Start a process

> [image: FABS for 12 common actions including, create, edit, and navigate.]
> **Do:** Use FABs for primary, positive actions

Avoid using a FAB for minor or destructive actions, such as:

- Archive or trash
- Alerts or errors
- Limited tasks like cutting text
- Controls better suited to a toolbar, like to adjust volume or font color

> [image: FABs for 18 minor or destructive actions, such as cut, trash, and volume.]
> **Don't:** Don’t use FABs for minor, overflow, unclear, or destructive actions

#### Anatomy

> [image: 2 elements of a FAB.]
> 1. Container
> 2. Icon

##### Container

The FAB is typically displayed in a square container. The container shouldn’t be covered by other elements, such as badges.

The container must have sufficient color contrast with the surface it’s placed on.

> [image: A bright colored FAB has high contrast with the background.]
> A FAB container color needs to stand out from its background

##### Icon

An icon in a FAB should be clear and understandable. When hovering over a FAB on web products, FABs should display a tooltip with an accompanying icon text label. Use a filled icon instead of an outlined icon.

A FAB shouldn't contain notifications or actions found elsewhere on a screen.

> [image: 4 FABs each with a simple icon.]
> **Do:** Use clear and simple icons such as add, message, or edit

> [image: 4 FABs each with an ambiguous icon.]
> **Don't:** Don’t use confusing or open-ended icons to symbolize less common actions

#### Adaptive design

In compact and medium breakpoints, the best place for the FAB is typically the lower right corner of a screen, since it’s easy to reach and is less likely to cover important content.

In expanded breakpoints, consider placing the FAB in the upper left corner, like in the navigation rail. This positions it as one of the first interactive elements people see when they land on the page.

Adjust the size of the FAB based on the context. Use a medium FAB for mobile layouts, and large FAB for tablets and large screens.

> [image: Large screen layout showing FAB in upper left region of the screen, below navigation rail icon.]
> For large screens, place the FAB in the upper left corner

> [image: A screen layout with several interactive elements. A single FAB is in the navigation rail.]
> **Do:** A FAB can be used within a navigation component, such as a navigation rail

> [image: A busy screen layout with 8 cards, each with their own FAB.]
> **Don't:** Individual components, such as cards, shouldn’t have their own FAB

#### Behaviors

##### Appearing

When a FAB animates on screen, it expands outward from a central point. The icon within it can be animated as well.

While FABs should be relevant to screen content, they aren't attached to the surface on which content appears. FABs move separately from other UI elements because of their relative importance.

**Screen transitions
**FABs can morph to launch related actions. When a screen changes its layout, the FAB should disappear and reappear during the transition.

**Reappearance
**The FAB should only reappear if it's relevant to the new screen. It should reappear in the same position, if possible.

> [video: FAB appearing from the bottom of the screen, moving to a position above the navigation bar.]
> FAB animating on screen

##### Expanding

The FAB can expand and adapt to any shape using a container transform transition pattern. This includes a surface that's part of the app structure, or a surface that spans the entire screen.

The FAB can also transition into a FAB menu. 

More on FAB menus (https://m3.material.io/m3/pages/fab-menu)

> [video: Compose FAB expands to container size, opening a draft email screen.]
> FABs can expand and adapt to any shape

##### Scrolling

FABs remain in place on scroll.

Extended FABs can collapse into a FAB on scroll and expand on reaching the bottom of the view.

> [video: Extended FAB collapsed into a FAB when scrolling on the page.]
> FABs stay in place above a scrolling background

##### Moving across tabs

When tabs are present, the FAB should briefly disappear, then reappear when the new content moves into place. This shows that the FAB is not connected to any particular tab.

> [video: FAB blinks away and reappears with new screen content.]
> **Do:** The FAB should disappear and reappear when switching pages

Don't animate the FAB with body content.

> [video: FAB moves horizontally when scrolling between tabs.]
> **Don't:** Don’t keep the FAB on screen when switching pages

## Accessibility

#### Use cases

People should be able to do the following using assistive technology:

- Navigate to and activate the FAB 
- Perform an action with the FAB 
- Expand and minimize an extended FAB

#### Interaction & style

Don't disable the FAB. If the action represented in the FAB is unavailable, the FAB shouldn't appear.

Ensure the icon has a minimum 3:1 contrast ratio with the container.

> [image: FAB with highly contrasting bright container and dark icon.]
> **Do:** FAB icons are above the 3:1 contrast ratio

> [image: FAB with low-contrasting dark container and dark icon.]
> **Don't:** Avoid using colors with a contrast below 3:1

#### Focus

Ensure the FAB is prioritized in the overall focus order to create an efficient experience for people who navigate UIs with assistive tech. 

On mobile, the focus order may start with the app bar, move to the navigation bar, and then skip past any other content on the page to land on the FAB.

Consider displaying a tooltip when the FAB is focused. This is supported on web.

> [image: A focused FAB with a tooltip saying “Compose” appearing below it.]
> Tooltips surface the FAB’s label when focused

#### Layout & position

To make it easier for users of screen readers to reach a primary action such as a FAB on expanded breakpoints, consider placing the FAB in the upper left region. 

However, it’s critical to test placement options with users to see if the upper left region is the best position in all browser windows. For compact and medium breakpoints, the best place for the FAB is the lower right corner of a screen.

> [image: FAB in the lower right region of a small screen.]
> In compact windows, place the FAB in the bottom trailing edge

> [image: FAB in the upper left region of a large screen.]
> In expanded windows, place the FAB in the navigation rail

To ensure accessibility for keyboard users on the web, avoid positioning the FAB in a way that completely obscures the focus indicator of an actionable element. 

It’s okay to partially cover the desired element, as long as the focus indicators are still visible.

> [image: FAB in the lower right region doesn’t obscure the focus indicator of an actionable icon.]
> **Do:** The FAB can partially cover an actionable element, as long as the focus indicator is still clearly visible

> [image: FAB in the lower right region obscures an actionable icon and its focus indicator.]
> **Don't:** Don’t completely obscure an actionable element and its focus indicator

#### Keyboard navigation

| **Keys** | **Actions** |
|---|---|
| **Tab** | Focus lands on the FAB |
| **Space** or **Enter** | Perform the default action on an item |

#### Labeling elements

The accessibility label should describe the action that the button is performing, such as **Compose a new message**.

> [image: Accessibility label and accessibility role of a FAB.]
> The accessibility label of the FAB with a pencil icon describes the action of composing a new message

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.41587918e51cca98.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### [Deprecated] FAB - Tertiary, small (`md.comp.fab.tertiary.small`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.tertiary.small.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.small.container.height` | 40dp |  |
| `md.comp.fab.tertiary.small.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.fab.tertiary.small.container.width` | 40dp |  |
| `md.comp.fab.tertiary.small.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.small.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.tertiary.small.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.tertiary.small.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.tertiary.small.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.tertiary.small.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.tertiary.small.icon.size` | 24dp |  |
| `md.comp.fab.tertiary.small.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.small.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.small.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.tertiary.small.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.small.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.small.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Surface, small (`md.fab.surface.small`)

| Token | Value | References |
|---|---|---|
| `md.fab.surface.small.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.fab.surface.small.container.height` | 40dp |  |
| `md.fab.surface.small.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.fab.surface.small.container.width` | 40dp |  |
| `md.fab.surface.small.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.fab.surface.small.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.fab.surface.small.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.fab.surface.small.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.fab.surface.small.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.fab.surface.small.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.fab.surface.small.icon.size` | 24dp |  |
| `md.fab.surface.small.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.fab.surface.small.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.fab.surface.small.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.fab.surface.small.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.fab.surface.small.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.fab.surface.small.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Primary, small (`md.comp.fab.primary.small`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.primary.small.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.small.container.height` | 40dp |  |
| `md.comp.fab.primary.small.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.fab.primary.small.container.width` | 40dp |  |
| `md.comp.fab.primary.small.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.small.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.primary.small.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.primary.small.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.primary.small.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.primary.small.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.primary.small.icon.size` | 24dp |  |
| `md.comp.fab.primary.small.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.small.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.small.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.primary.small.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.small.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.small.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Secondary, small (`md.comp.fab.secondary.small`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.secondary.small.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.small.container.height` | 40dp |  |
| `md.comp.fab.secondary.small.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.fab.secondary.small.container.width` | 40dp |  |
| `md.comp.fab.secondary.small.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.small.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.secondary.small.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.secondary.small.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.secondary.small.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.secondary.small.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.secondary.small.icon.size` | 24dp |  |
| `md.comp.fab.secondary.small.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.small.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.small.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.secondary.small.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.small.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.small.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Branded, large (`md.comp.fab.branded.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.branded.large.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.large.container.height` | 96dp |  |
| `md.comp.fab.branded.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.branded.large.container.width` | 96dp |  |
| `md.comp.fab.branded.large.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.large.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.branded.large.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.branded.large.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.branded.large.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.branded.large.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.branded.large.icon.size` | 48dp |  |
| `md.comp.fab.branded.large.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.large.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.large.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.branded.large.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.large.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.large.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Secondary, large (`md.comp.fab.secondary.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.secondary.large.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.large.container.height` | 96dp |  |
| `md.comp.fab.secondary.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.secondary.large.container.width` | 96dp |  |
| `md.comp.fab.secondary.large.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.large.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.secondary.large.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.secondary.large.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.secondary.large.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.secondary.large.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.secondary.large.icon.size` | 36dp |  |
| `md.comp.fab.secondary.large.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.large.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.large.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.secondary.large.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.large.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.large.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Primary, large (`md.comp.fab.primary.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.primary.large.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.large.container.height` | 96dp |  |
| `md.comp.fab.primary.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.primary.large.container.width` | 96dp |  |
| `md.comp.fab.primary.large.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.large.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.primary.large.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.primary.large.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.primary.large.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.primary.large.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.primary.large.icon.size` | 36dp |  |
| `md.comp.fab.primary.large.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.large.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.large.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.primary.large.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.large.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.large.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Tertiary, large (`md.comp.fab.tertiary.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.tertiary.large.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.large.container.height` | 96dp |  |
| `md.comp.fab.tertiary.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.tertiary.large.container.width` | 96dp |  |
| `md.comp.fab.tertiary.large.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.large.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.tertiary.large.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.tertiary.large.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.tertiary.large.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.tertiary.large.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.tertiary.large.icon.size` | 36dp |  |
| `md.comp.fab.tertiary.large.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.large.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.large.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.tertiary.large.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.large.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.large.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### [Deprecated] FAB - Surface, large (`md.comp.fab.surface.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.surface.large.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.large.container.height` | 96dp |  |
| `md.comp.fab.surface.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.surface.large.container.width` | 96dp |  |
| `md.comp.fab.surface.large.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.large.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.surface.large.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.surface.large.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.surface.large.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.surface.large.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.surface.large.icon.size` | 36dp |  |
| `md.comp.fab.surface.large.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.large.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.large.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.surface.large.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.large.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.large.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Secondary (`md.comp.fab.secondary`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.secondary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.container.height` | 56dp |  |
| `md.comp.fab.secondary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.secondary.container.width` | 56dp |  |
| `md.comp.fab.secondary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.secondary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.secondary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.secondary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.secondary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.secondary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.secondary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.secondary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.secondary.icon.size` | 24dp |  |
| `md.comp.fab.secondary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.secondary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.secondary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Primary (`md.comp.fab.primary`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.primary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.container.height` | 56dp |  |
| `md.comp.fab.primary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.primary.container.width` | 56dp |  |
| `md.comp.fab.primary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.primary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.primary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.primary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.primary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.primary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.primary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.primary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.primary.icon.size` | 24dp |  |
| `md.comp.fab.primary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.primary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.primary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Tertiary (`md.comp.fab.tertiary`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.tertiary.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.container.height` | 56dp |  |
| `md.comp.fab.tertiary.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.tertiary.container.width` | 56dp |  |
| `md.comp.fab.tertiary.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.tertiary.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.tertiary.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.tertiary.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.tertiary.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.tertiary.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.tertiary.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.tertiary.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.tertiary.icon.size` | 24dp |  |
| `md.comp.fab.tertiary.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.tertiary.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.tertiary.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Size - Large (`md.comp.fab.large`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.large.container.height` | 96dp |  |
| `md.comp.fab.large.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.fab.large.container.width` | 96dp |  |
| `md.comp.fab.large.icon.size` | 36dp |  |

### FAB - Size - Medium (`md.comp.fab.medium`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.medium.container.height` | 80dp |  |
| `md.comp.fab.medium.container.shape` | corner 20dp | `md.sys.shape.corner.large-increased` |
| `md.comp.fab.medium.container.width` | 80dp |  |
| `md.comp.fab.medium.icon.size` | 28dp |  |

### FAB - Size - Small (`md.comp.fab.small`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.small.container.height` | 40dp |  |
| `md.comp.fab.small.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.fab.small.container.width` | 40dp |  |
| `md.comp.fab.small.icon.size` | 24dp |  |

### FAB - Color - Tonal primary (`md.comp.fab.primary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.primary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.primary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.primary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.primary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.primary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Tonal secondary (`md.comp.fab.secondary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.secondary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.secondary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.secondary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.secondary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.secondary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Tonal tertiary (`md.comp.fab.tertiary-container`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.tertiary-container.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary-container.focused.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary-container.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.tertiary-container.hovered.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.tertiary-container.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.tertiary-container.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.tertiary-container.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Size - Regular (`md.comp.fab`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.container.height` | 56dp |  |
| `md.comp.fab.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.container.width` | 56dp |  |
| `md.comp.fab.icon.size` | 24dp |  |

### FAB - Color - Surface (`md.comp.fab.surface`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.surface.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.container.height` | 56dp |  |
| `md.comp.fab.surface.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.surface.container.width` | 56dp |  |
| `md.comp.fab.surface.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.surface.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.surface.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.surface.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.surface.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.surface.icon.size` | 24dp |  |
| `md.comp.fab.surface.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.surface.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.surface.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.surface.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### FAB - Color - Branded (`md.comp.fab.branded`)

| Token | Value | References |
|---|---|---|
| `md.comp.fab.branded.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.container.height` | 56dp |  |
| `md.comp.fab.branded.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.fab.branded.container.width` | 56dp |  |
| `md.comp.fab.branded.focus.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.fab.branded.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.fab.branded.hover.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.fab.branded.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.fab.branded.icon.size` | 36dp |  |
| `md.comp.fab.branded.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.fab.branded.lowered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.lowered.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.lowered.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.fab.branded.lowered.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.fab.branded.pressed.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.fab.branded.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

