# Bottom sheets

- Source: https://m3.material.io/components/bottom-sheets
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/aa6f9af2-d539-4b22-9af5-838e7cfc4a85.json
- Page updated (per site data): 2026-12-03T19:34:05.299Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use bottom sheets at compact and medium breakpoints
- Two variants: standard and modal
- Content should be secondary, and not the product’s main content
- Bottom sheets can be dismissed in order to interact with the main content

> [image: Side by side view of standard and modal bottom sheets.]
> 1. Standard bottom sheet
> 2. Modal bottom sheet

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/522fd47a354cd2f0 - token table not captured]

#### Differences from M2

- Color: New color mappings and compatibility with dynamic color
- Shape: Bottom sheets have a 28dp top corner radius
- Layout: New max-width of 640dp and an optional drag handle with an accessible 48dp hit target

> [image: M3 bottom sheet on mobile.]
> M3 bottom sheet

## Specs

#### Anatomy

Modal bottom sheets are above a scrim while standard bottom sheets don't have a scrim. Besides this, both variants of bottom sheets have the same specs.

> [image: Diagram of a bottom sheet’s container, drag handle, scrim.]
> 1. Container
> 2. Drag handle (optional)
> 3. Scrim (modal only)

#### Tokens & specs

Browse the component elements, attributes, tokens, and their values. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/75e530a1014802b3 - token table not captured]

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [image: 2 diagrams featuring bottom sheet elements in light and dark modes.]
> Bottom sheet color roles used for both light and dark themes:
> 
> 1. Scrim*
> 2. On surface variant
> 3. Surface container low
> 
> *On Android platforms, the scrim color and opacity is automatically handled by the system UI.

#### Measurements

Bottom sheets span the full window width up to 640dp. When the window width exceeds 640dp, bottom sheets adjust to have a top margin of 56dp and side margins of 56dp.

> [image: Bottom sheet on larger device with 56dp top and 56dp side margins.]
> Bottom sheet padding and size measurements

| Attribute | Value |
|---|---|
| Drag handle alignment (horizontal) | Center |
| Drag handle padding top/bottom | 16dp |
| Top margin | 72dp |
| Top margin (window width > 640dp) | 56dp |
| Start/end margin (window width > 640dp) | 56dp |
| Width | Full width, up to max-width 640dp |
| Height | Variable |

## Guidelines

> [image: 2 variants of bottom sheets.]
> 1. Standard bottom sheets
> 2. Modal bottom sheets

#### Usage

Bottom sheets display supplementary content and actions on a mobile screen.

> [image: Photo sharing bottom sheet with contact list, app icons, and action buttons.]
> Bottom sheet containing contacts and applications

Bottom sheets are a versatile component that can contain a wide variety of information and layouts, including menu items (in list or grid layouts), actions, and supplemental content.

> [image: Bottom sheet displaying 3 menu options.]
> Bottom sheet with menu items in a list

#### Anatomy

A container is the only required element of a bottom sheet. Bottom sheet layouts can vary widely to support the kinds of content they contain.

> [image: 3 elements of a bottom sheet.]
> 1. Container
> 2. Drag handle (optional)
> 3. Scrim (modal only)

##### Container

Bottom sheet containers hold all bottom sheet elements. Their size is determined by the space those elements occupy.

The container is the only required element of a bottom sheet. All other elements are optional.

> [image: Empty bottom sheet container.]
> Bottom sheets are flexible containers that adapt to their content and available space

##### List items (optional)

Lists are a continuous group of text or images. List items can include label text, icons, and text buttons, among other elements.

> [image: A bottom sheet displaying a list of actions for a song.]
> Bottom sheet containing a list with icons

##### Dividers (optional)

Dividers can be used to separate related content in bottom sheets.

> [image: Bottom sheet with image action buttons and contact list separated by an inset divider.]
> Bottom sheet with a divider separating kinds of actions

##### Media (optional)

**Thumbnail**
Bottom sheets can include thumbnails for an avatar or logo.

**Image**
Bottom sheets can include photos, illustrations, and other graphics, such as weather icons.

**Video**
Bottom sheets can include video.

> [image: A bottom sheet displaying various media formats, including thumbnails and images.]
> Bottom sheets can contain thumbnails, images, and video

#### Standard bottom sheets

Standard bottom sheets co-exist with the screen’s main UI region and allow for simultaneously viewing and interacting with both regions, especially when the main UI region is frequently scrolled or panned.

Use a standard bottom sheet to display content that complements the screen’s primary content, such as an audio player in a music app.

> [image: Bottom sheet with music player controls visible while browsing albums.]
> The music player in this standard bottom sheet allows people to control their music while browsing albums

At full-screen height, standard bottom sheets contain a collapse icon in an app bar to return to their initial position.

Standard bottom sheets can contain supplementary content that continues below the screen, such as location information over a map.

> [video: A standard bottom sheet over a map covers the full screen. The collapsible icon on the sheet is used to scroll it down.]
> A bottom sheet can have preset positions from full-screen height to preview

#### Modal bottom sheets

Like dialogs, modal bottom sheets appear in front of app content, disabling all other app functionality when they appear, and remaining on screen until confirmed, dismissed, or a required action has been taken.

> [image: A modal sheet with filter options to categorize files in the app.]
> A modal bottom sheet must be interacted with or dismissed. Its blocking behavior makes it suitable for a menu, such as in this files app, to help people focus on their available choices.

Use a modal bottom sheet as an alternative to inline menus or simple dialogs on mobile, especially when offering a long list of action items, or when items require longer descriptions and icons.

Modal bottom sheets are used in mobile apps only.

> [image: A modal bottom sheet displayed as an alternative to a traditional menu, presenting a list of actions.]
> Modal bottom sheets can be used instead of menus to present additional actions

##### Visibility

To provide access to its top actions, the initial vertical position of modal bottom sheets is capped at 50% of the screen height.

Modal bottom sheets whose contents exceed 50% of the screen height can then be pulled across the full screen and scrolled internally to access their remaining items.

> [image: A modal bottom sheet covering half of the screen, so both images and actions are accessible.]
> The initial vertical position of modal bottom sheets can't exceed 50% of the screen height

Modal bottom sheets appear when triggered by an action, such as tapping a button or an overflow icon. They can be dismissed by:

- Tapping a menu item or action within the bottom sheet
- Tapping the scrim
- Swiping the sheet down
- Using a close affordance within the bottom sheet’s app bar, if available

Display a close affordance in a full-screen modal bottom sheet.

> [image: A modal bottom sheet disappearing by tapping the scrim.]
> Tapping the scrim dismisses a modal bottom sheet

> [image: A modal bottom sheet disappearing by swiping the sheet down.]
> A modal bottom sheet can be dismissed by swiping the sheet down

#### Adaptive design

##### Compact breakpoints

At a compact breakpoint, like on mobile devices, bottom sheets extend across the width of a screen and are elevated above the primary content.

> [image: A bottom sheet extended to the width of a mobile screen.]
> Bottom sheets should extend to the width of the screen on mobile

##### Medium & expanded breakpoints

For larger screens at medium and expanded breakpoints, bottom sheets have a default max-width to prevent undesired layouts and awkward spacing. However, this can be overridden if needed. For more complex tasks and flows, consider using a non-transient surface such as a floating sheet.

> [image: A bottom sheet extended to its max-width on a large screen device, not spanning the full screen.]
> Bottom sheets on larger screens like tablet have a max width that can be overridden

At expanded breakpoints and larger, like on desktop, a bottom sheet can be swapped for a side sheet that shows similar content.

> [image: A side sheet on desktop.]
> Side sheets can contain the same content as bottom sheets and may be more suitable for desktop

#### Behavior

Bottom sheets can offer an expansion option where the sheet is fully raised and toggled between a collapsed and expanded state. This provides a more predictable footprint of the sheet, and can be set by the system or toggled by the user.

> [image: Bottom sheet fully raised, showing photo actions, sharing options, and albums to add the photo to.]
> A bottom sheet for sharing can appear fully raised if needed

> [image: Collapsed bottom sheet, showing a focused set of options.]
> Alternately, a bottom sheet for sharing can appear collapsed for a more focused set of actions

##### Custom positioning

The drag handle can be dragged or selected to change the bottom sheet height. 

Sheets should be able to cycle through preset heights and close completely without dragging. Selecting the drag handle should toggle through preset heights or close the sheet, while selecting the scrim should always close the bottom sheet.

If the bottom sheet has multiple preset heights but can’t use a drag handle, Material requires the inclusion of a single-pointer alternative to change height.

> [image: Bottom sheet with a visible drag handle that can be used to adjust its height.]
> Interacting with the drag handle can quickly move a bottom sheet through preset heights

> [image: A bottom sheet automatically resized to fit 1 row of photos.]
> A bottom sheet can automatically resize to another height after interacting with the drag handle

##### Scrolling

Bottom sheets can be horizontally scrolled, independent of the rest of the screen’s content.

> [image: Bottom sheet that can be scrolled horizontally.]
> Bottom sheets should be scrollable when their content exceeds the initial viewable area

##### Back

On Android, a gesture called predictive back (https://developer.android.com/develop/ui/compose/system/predictive-back) allows a person to swipe left or right on the bottom sheet. 

- Bottom sheet detaches from the left and right edges of the screen to signal it will close
- Previous screen is revealed in a preview

A list of compatible components is available in the gestures article (https://m3.material.io/m3/pages/gestures).

> [video: A bottom sheet is opened on a mobile photo app, then closed using a predictive back gesture.]
> Preview of the result of the gesture, **release** to commit, **fling** to commit, and **cancel**

## Accessibility

#### Use cases

People should be able to:

- Resize bottom sheets without having to rely on touch gestures

#### Interaction & style

##### Touch target area

The top 48dp portion of the bottom sheet is interactive when user-initiated resizing is available and the drag handle is present.

> [image: Touch target area of a bottom sheet.]
> To ensure touch target accessibility, the top portion of a bottom sheet can be reserved for resize interactions

##### Initial focus

The optional drag handle can be focused in the tab order and interacted with using non-touch inputs, such as keyboard or switch controls.

> [image: Focus on the drag handle of a bottom sheet.]
> Visible focus shown on the drag handle affordance

##### Dragging

Include a single-pointer alternative for any action that can be completed by dragging.

Drag handles should cycle the bottom sheet through available heights when selected. If a drag handle can’t be used, add a button to do this action.

> [image: Bottom sheet with focused drag handle at lower preset height.]
> Interacting with the drag handle can quickly move a bottom sheet through preset heights

> [image: Bottom sheet with drag handle at higher preset height.]
> A bottom sheet can automatically resize to another height after interacting with the drag handle

#### Keyboard navigation

| Keys | Actions |
|---|---|
| Tab | Focus lands on drag handle |
| **Space **or** Enter** | Toggles between available heights |

#### Labeling

Label only the drag handle. The accessibility role for the drag handle is **button**.

> [image: Labeled drag handle with role of button.]
> Label the drag handle

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.75e530a1014802b3.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Sheets - Bottom (`md.comp.sheet.bottom`)

| Token | Value | References |
|---|---|---|
| `md.comp.sheet.bottom.docked.container.shape` | corner 0dp | `md.sys.shape.corner.extra-large.top` |
| `md.comp.sheet.bottom.docked.drag-handle.height` | 4dp |  |
| `md.comp.sheet.bottom.docked.drag-handle.opacity` | opacity 0.4 |  |
| `md.comp.sheet.bottom.docked.drag-handle.width` | 32dp |  |
| `md.comp.sheet.bottom.docked.minimized.container.shape` | corner 0dp | `md.sys.shape.corner.none` |
| `md.comp.sheet.bottom.docked.modal.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.sheet.bottom.docked.standard.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.sheet.bottom.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.sheet.bottom.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |

