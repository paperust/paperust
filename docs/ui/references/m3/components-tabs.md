# Tabs

- Source: https://m3.material.io/components/tabs
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/f37f47ba-8e67-4f1e-98a3-3bea94879e52.json
- Page updated (per site data): 2026-12-02T21:36:23.109Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use tabs to group content into helpful categories
- Two variants: primary and secondary
- Tabs can horizontally scroll, so a UI can have as many tabs as needed
- Place tabs next to each other as peers

> [image: A bar of primary tabs with destinations labeled Flights, Trips, and Explore. And a bar of secondary tabs with destinations labeled Overview and Specifications.]
> 1. Primary tabs
> 2. Secondary tabs

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/26aa7eca29c81c71 - token table not captured]

#### Differences from M2

- Color: New color mappings and compatibility with dynamic color
- Layout: Icons and labels are now vertically centered within the container

> [image: Bar of primary tabs with destinations labeled Flights, Trips, and Explore]
> Tab icons and labels are positioned in the vertical center of the container

## Specs

#### Tokens & specs

Select a component variant below to see its elements, attributes, tokens, and their values.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/6039f0080a95df1e - token table not captured]

#### Primary tabs

> [image: 6 elements of primary tabs.]
> 1. Container
> 2. Badge (optional)
> 3. Icon (optional)
> 4. Label
> 5. Divider
> 6. Active indicator

##### Primary tabs color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [image: 7 color roles applied to primary tabs.]
> Primary tab color roles used for light and dark themes:
> 
> 1. Surface
> 2. Primary
> 3. Primary
> 4. On surface variant
> 5. On surface variant
> 6. Outline variant
> 7. Primary

##### Primary tabs states

> [image: Diagram of all primary tab states in both light and dark mode.]
> 1. Enabled (active destination)
> 2. Hover (active destination)
> 3. Focused (active destination)
> 4. Pressed (active destination)
> 5. Enabled (inactive destination)
> 6. Hover (inactive destination)
> 7. Focused (inactive destination)
> 8. Pressed (inactive destination)

#### Secondary tabs

> [image: 5 elements of secondary tabs.]
> 1. Container
> 2. Badge (optional)
> 3. Label
> 4. Divider
> 5. Active indicator

##### Secondary tabs color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [image: 5 color roles applied to secondary tabs in light and dark themes.]
> Secondary tab color roles used for light and dark themes:
> 
> 1. Surface
> 2. On surface
> 3. On surface variant
> 4. Outline variant
> 5. Primary

##### Secondary tabs states

> [image: Diagram of all secondary tab states in both light and dark mode.]
> 1. Enabled (active destination)
> 2. Hover (active destination)
> 3. Focused (active destination)
> 4. Pressed  (active destination)
> 5. Enabled (inactive destination)
> 6. Hover (inactive destination)
> 7. Focused (inactive destination)
> 8. Pressed (inactive destination)

#### Measurements

> [image: Diagram of measurements for 4 and 2 tabs per container, including icon and label placement.]
> Tabs are divided into equal sections, with labels and icons positioned vertically centered. The divider is included in the height, placed inside the container.

> [image: Diagram of Primary tab active indicator measurements.]
> Primary tab active indicators are inset 2dp on each side, have a fully rounded corner radius, and a minimum length of 24dp

| Attribute | Value |
|---|---|
| Container height (label text only) | 47dp |
| Container height (icon and label text) | 63dp |
| Icon size | 24dp |
| Divider height | 1dp |
| Primary active indicator height | 3dp |
| Secondary active indicator height | 2dp |
| Active indicator shape | 3, 3, 0, 0 |
| Active indicator minimum length | 24dp |
| Padding between inline icon and text | 8dp |
| Padding between inline text and badge | 4dp |
| Overlap of badge on stacked icon | 6dp |

## Guidelines

#### Usage

Tabs organize groups of related content that are at the same level of hierarchy.

> [image: Mobile screen with 3 tabs: video, photos and audio. Each tab has an an icon and text.]
> Tab labels can include icons and text. Text labels should be short.

There are two variants of tabs:

1. Primary tabs
2. Secondary tabs

Primary tabs are placed at the top of the content pane under app bars. They display the main content destinations.

Secondary tabs are used within a content area to further separate related content and establish hierarchy.

> [image: 3 primary tabs above 3 secondary tabs.]
> 1. Primary tabs
> 
> 2. Secondary tabs

##### Related content

Use tabs to group related content, not _sequential_ content.

> [image: Scrolling up and down through content, then swiping left through tabs.]
> **Do:** Utilize tabs to categorize related groups of content into clearly defined sets

> [image: Mobile screen with scrollable tabs of sequential content: Chapter 1, Chapter 2, Chapter 3 and Chapter 4.]
> **Don't:** Don’t use tabs to move through sequential content that needs to be read in a particular order. Instead, create hierarchy within the content using techniques like typography style and open space.

#### Anatomy

> [image: 6 components of tabs.]
> 1. Container
> 2. Icon (optional)
> 3. Badge (optional)
> 4. Label
> 5. Divider
> 6. Active indicator

##### Container

The container holds multiple tabs. Its contents can be fixed or scrollable.

It should always extend the full width of the window, with each tab equal in size.

The container is defined by a divider on the bottom edge to separate it from the content below. Content may scroll under the container.

> [image: Mobile screen with fixed tabs with a dotted border to illustrate the container area.]
> The container should span the full width of the window

##### Icon (optional)

Icons communicate the kind of content within a tab. Icons should be simple and recognizable.

> [image: Media screen with primary tabs with icons and labels.]
> Tabs can use a combination of labels and icons

Icons alone aren’t as effective as text labels at communicating complex content.

Use caution when representing tab content with icons alone, as an icon’s meaning may not be clear.

> [image: Mobile screen with tabs represented by icons for “wishlist” and “location”.]
> **Do:** Use icons that are globally recognized when using icons alone

> [image: Mobile screen with 1 tab labeled “Wishlist” and a second tab labeled “Orders” with an icon.]
> **Don't:** Don’t use tabs with both icons and text labels on only some tabs, but not others

##### Label

Text labels should clearly and succinctly describe the content within the tab.

Tab labels appear in a single row. Labels can use a second line if needed, with truncated text. Alternatively, scrollable tabs can allow room for longer titles.

> [image: A mobile app with the header “Fungi types” and primary tabs listing types of fungus.]
> Tab labels should be short and succinct. There should be a clear relationship to the title above.

When using scrollable tabs, the first visible tab should be offset by 52dp from the left side of the device for both web and mobile. The width of each tab is defined by the length of its text label.

Avoid using inconsistent padding on each tab.

> [image: Screen with scrollable tabs offset from the leading edge by 52dp.]
> **Do:** Offset the first scrollable tab 52dp from the leading edge so it's clear that more content is available

> [image: Screen with scrollable tabs, with labels truncated with ellipsis.]
> **Don't:** Don’t truncate labels unless required, as truncated text can impede comprehension

##### Badge (optional) 

Badges can be used on primary or secondary tabs to show notifications or updates related to a specific tab. Limit badge content to four characters, including a "+".

Once the user views the relevant content in the tab, the badge value should update or the badge should disappear entirely.

Small and large badges can both be used with tabs. Read the badge guidance (https://m3.material.io/m3/pages/badges/overview) for more details.

> [image: Media app with 3 tabs labeled “Video”, “Photos”, and “Audio”. “Photos” is badged with “999+”.]
> Badges are used to highlight notifications related to tab specific content

##### Active indicator

To differentiate an active tab from an inactive tab, apply an underline and color change to the active tab’s text and icon.

> [video: Screen showing the changing selection of a active tab.]
> An underline and color change differentiate an active tab from the inactive ones

#### Choosing the tab variant

Primary tabs should be used when just one set of tabs is needed.

Secondary tabs are necessary when a screen requires more than one level of tabs. These tabs use a simpler style of indicator, but their function is identical to primary tabs.

> [image: Mobile screen with primary tabs near the top of the screen.]
> Tabs can be joined with components like app bars, embedded in a specific UI region, or nested into components like cards and sheets. Tabs control the UI region displayed below them.

#### Placement

Tabs are displayed in a single row, with each tab connected to the content it represents. As a set, all tabs are unified by a shared topic.

Secondary tabs should always be placed below primary tabs.

> [image: Mobile screen with secondary tabs below the primary tabs.]
> Secondary tabs are found within other content to assist users with greater detail

#### Adaptive design

##### Compact

For fixed tabs, the maximum width for each tab should be determined by the width of the widest tab. The group of tabs should use a fluid margin and align to the center or leading edge of the body region.

Avoid using more than four tabs at once. At five or more tabs, the container becomes cramped.

> [image: 4 fixed tabs spaced to match one another.]
> Tabs can grow in width in relation to the number of items contained within

#### Behavior

##### States

By default, tabs inherit enabled states with one active state.

The inactive and active states of a tab can inherit a hover, focus, and pressed state.

> [image: 4 states of an active tab.]
> Enabled, hovered, focused, and pressed states for an active tab

##### Fixed tabs

Fixed tabs display all tabs in a set simultaneously. They are best for switching between related content quickly, such as between transportation methods in a map. To navigate between fixed tabs, tap an individual tab, or swipe left or right in the content area.

> [video: Mobile screen with fixed tabs, text only.]
> Fixed tabs allow users to see all possible kinds of content available

##### Tap a tab

Tapping a tab selects it.

> [video: Tapping a tab selects it.]
> Tapping on a tab directly

##### Swipe within the content area

To navigate between tabs, users can swipe left or right within the content area.

> [video: Swiping left or right on the content area moves the focus between fixed tabs.]
> Users can swipe between fixed tabs to see related content quickly

Use caution when placing other swipeable content (such as interactive maps or list items) in the content area.

> [video: Scrolling up and down through content, then swiping left through tabs.]
> **Do:** Use different gesture directions when using tabs

> [video: When scrolling up through content, tabs scroll behind the top app bar then reappear when scrolling back down.]
> **Don't:** Avoid placing swipeable items in the content area of a UI that has tabs, as the user may mistakenly swipe the wrong component

##### Scrollable tabs

When a set of tabs can't fit on screen, use scrollable tabs. Scrollable tabs can use longer text labels and a larger number of tabs. They are best used for browsing on touch interfaces.

> [video: Scrolling left and right on scrollable tabs.]
> Padding should remain the same when using scrolllable tabs and long labels

##### Scrolling content

When a screen scrolls up and down through content, tabs can either be fixed to the top of the screen, or scroll off the screen. If they scroll off the screen, they will return when the user scrolls upward.

> [video: A music app with fixed tabs at top of the screen, and cards scroll beneath the tabs.]
> Tabs can be used to create elevation

> [video: When scrolling up through content, tabs scroll off screen, then reappear when scrolling back down.]
> **Do:** Tabs can scroll offscreen on scroll, and reappear when the page is scrolled up

> [video: Tabs hidden behind an app bar while scrolling.]
> **Don't:** Don’t scroll tabs behind app bars. When tabs are attached to a component, they should appear and move as a single unit.

## Accessibility

#### Use cases

People should be able to use assistive tech to:

- Undertake actions or invoke navigation to a new destination
- Select an action or destination from an off-screen tab
- Maintain access to primary actions when the content is in a scrolled state

#### Interaction & style

##### Touch

- When a user taps on an icon button, a touch ripple appears, indicating interaction feedback
- The selected indicator becomes active and shifts into position once the touch has been engaged

> [video: The ripple effect resulting from tapping on an action item.]
> Touch: Tap

##### Scrollable

- When a set of tabs cannot fit on screen, scrollable tabs are used. They are best used for browsing on touch interfaces.
- To navigate between scrollable tabs, users swipe the set left or right. Users can also use arrow/tab to navigate through.
- It's **not recommended** to loop a tab set where it scrolls infinitely. This can trap users who are navigating linearly with a screen reader.
- To select an individual tab, users tap or press space/enter.
- Horizontal scrolling tabs meet accessibility requirements because they need to increase in width to respond to label text without affecting the layout, and horizontal scrolling is necessary to view those labels.

> [video: Swiping right and left scrolls through tabs when scrolling is enabled.]
> Scrollable tabs

##### Cursor

- When hovered, the hover state appears, providing a visual cue that the icon button is interactive. When clicked (in both active and inactive states), a ripple appears and the indicator shifts into position, showing the user feedback.

> [video: Hover state appears when hovering over tabs, clicking on them changes the state to active.]
> Cursor: Hover, Click

##### Keyboard & switch 

- When tabbed, a focus indicator appears, providing a visual cue to the user that the destination is now selected
- When the user engages with the selected tab via **Space** or **Enter** in active states, the user is taken to a new destination
- Within the tab menu, the user is able to arrow/tab through the menu items, **Space** or **Enter** to select an item, or tab to exit the active state

> [video: Tabbing through navigation items. The focus indicator appears when an item is selected.]
> Keyboard/Switch: **Tab**, **Space** or **Enter**, **Arrow**

##### Avoid applying density by default

Don't apply density to tabs by default — this lowers their targets below our best practice of 48x48 CSS pixels. Instead, give people a way to choose a higher density, like selecting a denser layout or changing the theme.

To ensure that this density setting can be easily reverted when it's active, keep all the targets to change it at minimum 48x48 CSS pixels each.

#### Initial focus

On arrow/tab in a tab menu, the active indicator appears on the first interactive element, providing feedback to the user that it is selected. The user is then able to tab to additional interactive elements until all available items are complete within the tab menu.

> [video: Arrow or Tab being used to navigate through a tab menu.]
> **Do:** Use Arrow/Tab to navigate through items

> [video: Space or Enter being used to navigate through a tab menu.]
> **Don't:** Don't use Space/Enter for navigating tabs. Space/Enter is only used for completing actions.

#### Keyboard navigation

| Keys | Actions |
|---|---|
| Arrow | Focus lands on the next available navigation destination |
| **Space** or **Enter** | Activates the focused navigation destination |
| Arrow | Allows navigation through menu items |

#### Labeling elements

When the visible UI text is ambiguous, or there is no visible UI text, accessibility labels need to be more descriptive. For example, an icon button that visually represents a video camera requires additional information in its accessibility label to clarify the icon’s intent.

> [image: Small device screen  with the tab highlighted and the label and role illustrated.]
> While the icon visually represents a video camera, the accessibility label for this tab clarifies its function: **Video format media content**

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.6039f0080a95df1e.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Tabs - Secondary navigation (`md.comp.secondary-navigation-tab`)

| Token | Value | References |
|---|---|---|
| `md.comp.secondary-navigation-tab.active-indicator.height` | 2dp |  |
| `md.comp.secondary-navigation-tab.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.secondary-navigation-tab.container.height` | 48dp |  |
| `md.comp.secondary-navigation-tab.container.shape` | corner 0dp | `md.sys.shape.corner.none` |
| `md.comp.secondary-navigation-tab.divider.height` | 1dp |  |
| `md.comp.secondary-navigation-tab.focus.indicator.outline.offset` | -3dp | `md.sys.state.focus-indicator.inner-offset` |
| `md.comp.secondary-navigation-tab.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.secondary-navigation-tab.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.secondary-navigation-tab.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.secondary-navigation-tab.label-text.line-height` | line height 20sp | `md.sys.typescale.title-small.line-height` |
| `md.comp.secondary-navigation-tab.label-text.size` | size 14sp | `md.sys.typescale.title-small.size` |
| `md.comp.secondary-navigation-tab.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.secondary-navigation-tab.label-text.font` |
| `md.comp.secondary-navigation-tab.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.title-small.weight` |
| `md.comp.secondary-navigation-tab.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.secondary-navigation-tab.with-icon.icon.size` | 24dp |  |

### Tabs - Primary navigation (`md.comp.primary-navigation-tab`)

| Token | Value | References |
|---|---|---|
| `md.comp.primary-navigation-tab.active-indicator.height` | 3dp |  |
| `md.comp.primary-navigation-tab.active-indicator.shape` | corner 3dp |  |
| `md.comp.primary-navigation-tab.active.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.primary-navigation-tab.active.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.primary-navigation-tab.active.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.primary-navigation-tab.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.primary-navigation-tab.container.height` | 48dp |  |
| `md.comp.primary-navigation-tab.container.shape` | corner 0dp | `md.sys.shape.corner.none` |
| `md.comp.primary-navigation-tab.divider.height` | 1dp |  |
| `md.comp.primary-navigation-tab.focus.indicator.outline.offset` | -3dp | `md.sys.state.focus-indicator.inner-offset` |
| `md.comp.primary-navigation-tab.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.primary-navigation-tab.inactive.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.primary-navigation-tab.inactive.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.primary-navigation-tab.inactive.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.primary-navigation-tab.with-icon-and-label-text.container.height` | 64dp |  |
| `md.comp.primary-navigation-tab.with-icon.icon.size` | 24dp |  |
| `md.comp.primary-navigation-tab.with-label-text.label-text.line-height` | line height 20sp | `md.sys.typescale.title-small.line-height` |
| `md.comp.primary-navigation-tab.with-label-text.label-text.size` | size 14sp | `md.sys.typescale.title-small.size` |
| `md.comp.primary-navigation-tab.with-label-text.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.primary-navigation-tab.with-label-text.label-text.font` |
| `md.comp.primary-navigation-tab.with-label-text.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.title-small.weight` |

