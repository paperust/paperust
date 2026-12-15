# Lists

- Source: https://m3.material.io/components/lists
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/6d4033c2-f92c-4c43-b585-b3bce8468d48.json
- Page updated (per site data): 2026-12-08T13:06:26.595Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use lists to help people find a specific item and act on it
- Order list items in logical ways, like alphabetical or numerical
- Keep items short and easy to scan
- Show icons, text, and actions in a consistent format
- Choose between standard and segmented styles

> [image: 1 list contains 3 items, each with a label text, supporting text, and trailing text. A music app shows list items with leading images.]
> A list item's label text, supporting text, image, and trailing icon can be customized to create a variety of lists

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/11cb6b2ed0f6dee4 - token table not captured]

#### M3 Expressive update

Lists have a new segmented visual style, improved selection treatment, and support for slots. More on M3 Expressive (https://m3.material.io/blog/building-with-m3-expressive)

**December 2025** 

Variants:

- Added **expressive** list

  - Recommended for new designs

- List (baseline) is still available

New visual styles:

- Standard or segmented
- Highlighted selection states
- Flexible slots

Supported platforms:

- Android Views (MDC-Android) (https://github.com/material-components/material-components-android/blob/master/docs/components/List.md#m3-expressive)
- Jetpack Compose (https://developer.android.com/reference/kotlin/androidx/compose/material3/package-summary#ListItem%28kotlin.Function0,androidx.compose.ui.Modifier,kotlin.Function0,kotlin.Function0,kotlin.Function0,kotlin.Function0,androidx.compose.material3.ListItemColors,androidx.compose.ui.unit.Dp,androidx.compose.ui.unit.Dp%29)

> [image: 2 party planning lists with 2 completed list items each. In 1 list, the selected items are highlighted.]
> Expressive lists feature improved selection states

#### Differences from M2 to M3 baseline

- **Color:** New color mappings and compatibility with dynamic color
- **Layout:** Padding and spacing rules are updated to be more consistent
- **Height:** The tallest element within a list item determines the list item’s height - either 56dp, 72dp, or 88dp
- **Alignment:**

  - In most cases, elements in a list item are middle-aligned
  - If a list is 88dp or larger, or contains three or more lines of text, elements are top-aligned

> [image: 3 variants of lists in M2.]
> M2: Non-standard heights and alignments

> [image: 3 variants of lists in M3 baseline.]
> M3 (baseline): Standardized heights and alignments

## Specs

#### Variants

##### Expressive lists

Use the expressive list variant for more flexible styling, highlighted selection states, and customizable slots.

> [image: 2 expressive lists: a photos list on a tablet, and a song list on mobile.]
> An **expressive list** has a segmented style and round corners

##### Baseline lists

Baseline lists are still available to use, but don’t have the latest visual style, selection treatment, and slot functionality.

On web, expressive lists are built on top of baseline lists.

See baseline list specs (https://m3.material.io/m3/pages/lists/specs#94cf7f4d-fe29-4fab-9aae-a99e9b754329)

> [image: 3 baseline list items with square corners.]
> **Baseline list items** have square corners and standard colors

| **Variants** | **M3** | **M3 Expressive** |
|---|---|---|
| Lists (expressive) | -- | Available |
| Lists (baseline) | Available | Not recommended. Use expressive lists instead. |

#### Configurations

##### Styles

The standard and segmented styles are a visual choice, and don’t affect a list’s behavior.

> [image: A standard list and segmented list in dark mode.]
> 1. Standard
> 2. Segmented

##### List selection

A list can have only one selection mode at a time. For example, a single-action list can change to a multi-select list, but can’t be both at once.

> [image: A single-action list with 4 items and no additional actions.]
> In a **single-action list**, each item is a single tappable area

> [image: A list with 4 items. Each item has 2 trailing icons for additional actions.]
> **Multi-action list** items include a primary action, and one or more secondary actions

> [image: A list with radio buttons and 1 item selected.]
> A **single-select list**

> [image: A list with checkboxes and 2 items selected.]
> A **multi-select list**

##### List interactions

Lists can:

- Expand and collapse (https://m3.material.io/m3/pages/lists/guidelines#90a236ee-b587-4361-8911-34006f25a6f1)
- Swipe to reveal (https://m3.material.io/m3/pages/lists/guidelines#01204f7d-ce32-4739-aece-e95db24858c9)*

More on list interaction accessibility (https://m3.material.io/m3/pages/lists/accessibility#a6f937f5-3e1f-4db4-ba35-ac6dd9fef140)

> [video: 1 list item expands into a list with 6 items, then collapses.]
> A list can **expand** to include multiple items

> [image: A list item is swiped, and reveals 3 more actions.]
> A list item can be **swiped** to reveal more actions

| **Category** | **Configuration** | **M3** | **M3 Expressive** |
|---|---|---|---|
| Styles | Standard | Available | Available |
| Segmented | -- | Available |  |
| Selection modes | Single-action, multi-action, single-select, multi-select | Available | Available |
| Interactions | Expand, swipe* | Available | Available |

* Swipe-to-reveal interactions are only available on Android Views

#### Tokens & specs

Use the table's menu to select a token set. The **common** set combines baseline tokens with new expressive shapes and sizes. The **expand** set has tokens for the expand interaction. Learn about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/6c818a16475113bd - token table not captured]

#### Anatomy

> [image: Diagram with 10 elements that can be included in lists.]
> Container and label text are required. All other elements are optional:
> 
> 1. Container
> 2. Overline
> 3. Label text
> 4. Trailing text
> 5. Supporting text
> 6. Trailing icon
> 7. Divider
> 8. Leading avatar
> 9. Leading icon
> 10. Leading media - image or video

##### Flexibility & slots

The M3 Design Kit (https://www.figma.com/community/file/1035203688168086460) includes lists with custom slots for designing flexible item layouts. Think of a custom list as a container with three different slots: leading, content, and trailing. Each slot can hold a different element.

###### **Slot accessibility**

Slots are not accessible by default. Consider the following:

- Elements must follow the rules, structure, and interaction patterns for lists
- Use standard list item padding
- Target size must be at least 48x48dp
- Don't add interactive elements that make the list item difficult to navigate, especially for people using screen readers

More on required accessibility guidelines (https://m3.material.io/m3/pages/lists/accessibility#538f23f7-689c-4516-bfc8-5f6933a43f5e)

> [image: A diagram with leading, content, and trailing slots.]
> **Caution:** Reserve the use of slots for use cases that maintain the list’s accessibility and functionality
> 
> 1. Leading slot
> 2. Content slot
> 3. Trailing slot

warningCaution:Slots require custom code implementation that you must create and maintain

The **leading** and **trailing** slot positions must be a smaller width than the **content** section.

1. **Leading slots** can contain:

- Elements: Avatar, checkbox, icon, image, radio button, switch, or video thumbnail
- Customizations: Badge* or larger image

2. **Content slots** must be the largest-width slot and can contain:

- Default content: Label text, supporting text
- Optional add-ons: Badge*, icon, in-line label, or more text elements
- Avoid long lines of text to preserve readability

3. **Trailing slots** can contain:

- Elements: Checkbox, icon, icon button, radio button, or switch
- Trailing text

* Adding badges isn't supported on web

> [image: Slot diagram showing slot placement in the middle of the list.]
> The content slot must be the largest section, placed in the middle of the list item

###### Selection lists

For selection lists, use only one selection interaction per list item.

> [image: A selected list item with a checkmark in the leading slot.]
> **Do:** Use only one selection interaction per list item

> [image: A selected list item with both a checkmark in the leading slot and a bookmark in the trailing slot.]
> **Don't:** Don't use multiple selection interactions in one item

#### Color

Color values are implemented through design tokens. For designers, this means working with color values that correspond with tokens. In implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [image: 10 list element color roles in light mode and dark mode.]
> List color roles used for light and dark themes:
> 
> 1. Surface
> 2. On surface variant
> 3. On surface
> 4. On surface variant
> 5. On surface variant
> 6. On surface variant
> 7. Outline variant
> 8. Primary container
> 9. On primary container
> 10. On surface variant

#### States

States are visual representations used to communicate the status of a component or an interactive element. Learn more about interaction states

 (https://m3.material.io/m3/pages/interaction-states/overview)More on list focus (https://m3.material.io/m3/pages/lists/accessibility#f7e067e1-722f-40c5-a95a-63929869bf3e)

##### Default list items

> [image: 6 default list states in light and dark mode.]
> 1. Enabled
> 2. Disabled
> 3. Hovered
> 4. Focused
> 5. Pressed
> 6. Dragged

##### Selected list items

> [image: 6 selected list states in light and dark mode.]
> 1. Enabled
> 2. Disabled
> 3. Hovered
> 4. Focused
> 5. Pressed
> 6. Dragged

#### Measurements

> [image: Size and padding measurements for list items.]
> List item alignment, padding, and size measurements. The icon button height is dynamic, and automatically adjusts to fill the list item height.

##### Shape morphing

When a list item is selected, the corner shape changes to highlight the active item:

- Unselected corner radius: 4dp inner, 16dp outer
- Selected corner radius: 16dp

> [image: A 3-item list. The middle item is unselected, with a 4dp corner radius.]
> Unselected list items have a 4dp inner corner radius, and 16dp outer corner radius

> [image: A 3-item list. The middle item is selected, with a 16dp corner radius.]
> Selected list items have a 16dp corner radius all around

#### List (baseline)

The baseline list variant is available and continues to work in existing products. However, the expressive list (https://m3.material.io/m3/pages/lists/specs#ebf87f58-d5bf-4cb5-a856-d2bb104eec4d) variant is recommended for new designs.

##### Tokens & specs

Baseline list tokens are in the **common** token set. Note: This set also includes several expressive tokens.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/6c818a16475113bd - token table not captured]

##### Color

Color values are implemented through design tokens. For designers, this means working with color values that correspond with tokens. In implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [image: 9 baseline list element color roles in light and dark mode.]
> List color roles used for light and dark themes:
> 
> 1. Surface
> 2. On surface
> 3. On surface variant
> 4. On surface variant
> 5. On surface variant
> 6. Outline variant
> 7. Primary container
> 8. On primary container
> 9. On surface variant

##### States

States are visual representations used to communicate the status of a component or interactive element.

> [image: 6 baseline list states in light and dark mode.]
> 1. Enabled
> 
> 2. Disabled
> 
> 3. Hovered
> 
> 4. Focused
> 
> 5. Pressed
> 
> 6. Dragged

##### Layout

###### One-line lists

> [image: Alignment, padding, and size specifications for baseline list items with 1 line of text.]
> Baseline one-line list alignment, padding, and size measurements

> [image: Measurements for a 3-item list with 1 line each.]
> Baseline list item measurements and padding

###### Two-line lists

> [image: Alignment, padding, and size specifications for baseline list items with 2 lines of text.]
> Baseline two-line list alignment, padding, and size measurements

> [image: Measurements for a 3-item list with 2 lines each.]
> Baseline list item measurements and padding

###### Three-line lists

> [image: Alignment, padding, and size specifications for baseline list items with 3 lines of text.]
> Baseline three-line list alignment, padding, and size measurements

> [image: Measurements for a 3-item list with 3 lines each.]
> Baseline list item measurements and padding

| Attribute | Value |
|---|---|
| Label alignment | Center |
| Label alignment when height is 88dp or taller | Top |
| Label left padding | 16dp |
| Leading element alignment (vertical) | Center |
| Leading element alignment (vertical) when height is 88dp or taller | Top |
| Leading element left padding | 16dp |
| Leading icon alignment (vertical) | Top |
| Leading icon top padding | 8dp |
| Leading icon top padding when height is 88dp or taller | 12dp |
| Trailing element alignment (vertical) | Center |
| Trailing element alignment (vertical) when height is 88dp or taller | Top |
| Trailing element left padding | 16dp |
| Trailing element right padding | 24dp |
| Padding above/below divider | 0dp |
| Targets | 48dp |
| Divider full-width | 100% |
| Divider inset left padding | 16dp |
| Divider inset right padding | 24dp |

##### Configurations

###### Leading avatar

> [image: 1, 2, and 3-line list items with and without a leading avatar and trailing checkbox, in dark mode.]
> 1. With leading avatar
> 2. With leading avatar and trailing checkbox

###### Leading image or thumbnail

> [image: 1, 2, and 3-line list items with and without a leading image and trailing checkbox, in dark mode.]
> 1. With leading image
> 2. With leading image and trailing checkbox

###### Leading video

> [image: 1, 2, and 3-line list items with and without a leading video and trailing checkbox, in dark mode.]
> 1. With leading video
> 2. With leading video and trailing checkbox

###### Leading icon

> [image: 1, 2, and 3-line list items with and without a leading icon and trailing checkbox, in dark mode.]
> 1. With leading icon
> 2. With leading icon and trailing checkbox

###### Text-only

> [image: 1, 2, and 3-line text only list items with and without a trailing checkbox, in dark mode.]
> 1. With text only
> 2. With text and trailing checkbox

###### Leading checkbox

> [image: 1, 2, and 3-line list items with and without a leading checkbox and trailing text, in dark mode.]
> 1. With leading checkbox
> 2. With leading checkbox and trailing text

###### Leading radio button

> [image: 1, 2, and 3-line list items with and without a leading radio button and trailing text, in dark mode.]
> 1. With leading radio button
> 2. With leading radio button and trailing text

###### Trailing switch

> [image: 1, 2, and 3-line list items with and without a leading icon and trailing switch, in dark mode.]
> 1. With trailing switch
> 2. With leading icon and trailing switch

## Guidelines

> [image: 3 list items show different layout options, with varying sizes of elements in the leading slot.]
> Lists can include a range of layout combinations:
> 
> 1. Leading images, videos, icons, or avatars
> 2. Trailing text, icons, or icon buttons

#### Usage

Lists are vertical groups of text, icons, images, and other elements, optimized for reading comprehension.

List items can contain multiple actions at once, like selection, icon buttons, overflow menus, and more.

> [image: 3 list items with avatars using different expressive shapes.]
> A clear visual hierarchy makes lists easy to scan and read

Use lists for communicating or selecting discrete items, such as choosing from a set of colors.

> [image: A list of colors with Periwinkle selected.]
> Lists are an organized way to add imagery and supporting elements to selection. In this color selection example, the list contains color swatches, color names, and a checkbox action.

A list should be easy to scan. Any element can be used to anchor and align list item content.

Place supporting visuals and primary text in the same position in each list item.

Don’t vary the position of elements within a list.

> [image: 4 versions of the same list highlighting avatar and text alignment.]
> 1. Sample list
> 2. Content placement in a row
> 3. Supporting visuals are aligned for easy scanning
> 4. Primary text is aligned for easy scanning

List items can adapt to different lengths of text:

**Label text only
**A list item can contain a single line of label text. If the text doesn’t fit on one line, it can wrap or be truncated.

**Label text with supporting text
**A list item can include supporting text below the label text. Both the label and supporting text can wrap or be truncated.

> [image: 3 lists show items with label text only, label text with 1-line of supporting text, and label text with 2-lines of supporting text.]
> Three examples of list item sizes:
> 
> 1. Label text only
> 2. Label text with supporting text on one line
> 3. Label text with supporting text that wraps to two lines

#### Anatomy

> [image: List diagram with 10 elements.]
> Container and label text are required. All other elements are optional:
> 
> 1. Container
> 2. Label text
> 3. Supporting text
> 4. Trailing text
> 5. Trailing icon
> 6. Trailing selection control - checkbox, radio button, switch
> 7. Leading avatar container
> 8. Leading avatar text
> 9. Leading icon
> 10. Leading media - image or video

##### Container

List containers hold all list items and their elements. List item size is determined by the tallest element within the list item. See layout measurements (https://m3.material.io/m3/pages/lists/specs#1824b94d-7d17-4a29-889f-d277037a1313)  

When a list item features an image, consider customizing the container color to use a content-based color scheme. This should be applied to either the enabled state or for an interaction.

> [video: A song list with a leading images. When selected, a list item’s container matches the image’s color scheme.]
> A list item can include a leading image and a vibrant color

##### Label & supporting text

Keep label text brief.   

To ensure list items are scannable:

- Limit supporting text to one to three lines
- Truncate supporting text, depending on screen size

See adaptive guidance (https://m3.material.io/m3/pages/lists/guidelines#561cc637-aa43-4055-be1e-0716faeef7af)

> [image: A list item with a leading image, concise label text “Art events”, and 2 lines of truncated supporting text.]
> Limit supporting text to one to three lines

##### Icons

**Leading icon**
A leading icon should provide a quick visual cue that relates to the item's label text, helping people scan the list.

**Trailing icon**
A trailing icon shows an item's status, like locked or pinned. It isn't interactive.

To add a trailing action, use an icon button instead. Use selection controls (https://m3.material.io/m3/pages/lists/guidelines#b40fa0fa-91da-4dd0-baa4-fe4010a7b53c) to let people select an item or turn a setting on or off.

> [image: A list of items with leading and trailing icons on a mobile device.]
> 1. A leading icon should relate to the label text
> 2. A trailing icon shows status, like a locked or pinned state

##### Leading media

List items can contain a leading avatar, image, or video. Anchor visuals to the leading edge of the list to improve scannability.

Leading video thumbnails can open a video player or even play within the list.

> [image: A list of plants with images at leading edge.]
> **Do:** Place supporting visuals, like thumbnails, at the leading edge of a row to improve scannability

> [image: A list of plants with an image in the middle of the row makes it difficult to align the name and price.]
> **Caution:** Avoid placing visuals in the center of a row because it makes the list difficult to scan

###### Avatars

List items can include images in circular or expressive shapes to represent a person or entity.

Use square or rectangular images for other content, such as products or videos.

> [image: List of contacts with avatars with a circular, expressive crop to indicate a person.]
> Use an expressive, circular avatar to represent a person or entity

###### Primary & secondary action areas

Use size and color to draw attention to the most important aspect of the list item, usually the primary action area or key content.

More on multi-action lists (https://m3.material.io/m3/pages/lists/guidelines#db85439b-0e67-43b0-a2dc-61395738af64)

> [image: A folder icon in the primary action area takes up the full height of the list item.]
> The primary action takes up more space:
> 
> 1. Primary action area
> 
> 2. Secondary action area

> [image: A list item has an avatar in the more distinguishing content position on the left, and “15 mins” trailing text on the right.]
> Align content by importance:
> 
> 1. More distinguishing content
> 
> 2. Less distinguishing content

##### Trailing text

Trailing text can provide additional meta-information about a list item, such as a price, count, or other details.

> [image: The date “Nov 17” as trailing text in a concert ticket list item.]
> Use trailing text for supplemental details, like a price, count, or date

##### Selection controls

Selection controls display list item actions. Position controls at the leading or trailing end of a list item:

- Use checkboxes to select multiple items
- Use switches to toggle settings on or off
- Use radio buttons to select a single item

> [image: 3 lists with different selection controls.]
> List items with: 
> 
> 1. Checkboxes
> 2. Switches 
> 3. Radio buttons

##### Gaps & dividers

Gaps or dividers can separate lists into items and groups:

- Use **gaps** for contained lists. Gaps leverage expressive shape and containment tactics.
- Limit **dividers** to uncontained or complex lists, only when a stronger visual separation is necessary.

> [image: Filled list items in an inbox separated by gaps.]
> **Do:** Use **segmented gaps** and filled list items to define a list group

> [image: An uncontained list with city names separated by dividers.]
> **Caution:** Limit the use of **dividers** to uncontained lists

#### Adaptive design

##### Line length

In fluid layouts, avoid excessively long lines of text when expanding containers and text-heavy components. This often means changing margins and typography properties as the container scales.

> [image: 4 list items with 2-line supporting text have adjusted margins to preserve readability.]
> **Do:** Adjust margins to create a more comfortable line length for reading

Adapt the width of the list container based on a line’s length, or by switching to a multi-column layout.

> [image: List items in a 2-column layout, with each item showing text preview.]
> **Do:** A multi-column layout can help break up content when needed

The ideal line length for text is typically between 40 to 60 characters, but large-screen devices can accommodate up to 120 characters per line. If a line of text is close to 120 characters in length, consider increasing the line height to improve readability .

> [image: List items with elongated line length.]
> **Don't:** Don’t scale components without adjusting other affected areas of the screen, such as text length. This can result in line lengths that make reading difficult.

A list with a compact breakpoint can become part of a two-column layout at an expanded breakpoint, adjusting the amount of information shown in each list item.

> [video: Animation of a list on mobile and the same list adapted into a 2-column layout on desktop.]
> Reduce the amount of information shown at compact breakpoints

##### Adapt list elements & layout

Lists can change their layout to adapt to different breakpoints. This affects the size and placement of content.

For example, a list at a compact breakpoint can adjust margins, spacing, or density to better fit an expanded window.

> [video: Photo list on mobile expands to allow larger images and longer descriptions on a tablet.]
> On larger screens, lists can show more content, like supporting text and larger imagery

##### Swap components

Lists are just a compact composition of images, text, and actions. Other components, like cards and carousels, use the same elements but take up more space.   

At larger breakpoints, consider swapping a list to a component with a similar purpose to take advantage of available space.

> [video: A mobile photo list changes into cards in a larger window.]
> Information displayed in list items on mobile can change to cards on tablet and desktop

##### Compact breakpoints

Lists should extend edge-to-edge in compact windows. Selecting a list item should open a page with the details.

> [video: When opened, a mobile photo list item expands to fill the width of the screen.]
> On small screens, people can navigate between lists and full-screen detailed views

##### Medium & expanded breakpoints

Medium and expanded breakpoints, such as tablet and desktop screens, can display primary and secondary content in the same view.

For example, a list and the detailed information can appear side-by-side.

> [image: A larger screen displays list items and a detailed expansion of one item on the same screen.]
> On larger screens, a list-detail view can be more appropriate

At a larger breakpoint, a list may transform into a carousel.

> [video: A photo list with thumbnails in a compact window expands into a carousel with large images in an expanded window.]
> Lists can transform into carousels in expanded windows

Lists can also show more or less content as they scale up and down in size.

For example, a list item can reveal more content when the component expands.

> [video: A list expands from a compact to a medium window. The expanded items show supporting text.]
> List items reveal supporting text at expanded breakpoints

#### Behavior

##### List selection modes

The selected state applies to the entire list item. For example, when an item with a checkbox is selected, both the list item and the checkbox show a selected state.

###### Single-select

Lists can feature a single-selection component such as a radio button.

Single-select list items:

- Don’t support multi-actions
- Can’t have secondary nested actions
- Shouldn’t use checkboxes

> [image: A 3-item list with radio buttons, with 1 item selected.]
> Use radio buttons to allow a single selection in a list

###### Multi-select

Multi-select lists allow for multiple list items to be toggled on.

Multi-select list items:

- Pair well with checkboxes and switches
- Can’t have secondary nested actions
- Shouldn’t use radio buttons

> [image: A 3-item list with checkboxes and 2 items selected.]
> Use checkboxes or switches for multi-select lists

###### Single-action

In a single-action list, the entire list item performs one action, such as navigating to a new page.

Single-action list items:

- Can’t have secondary nested actions
- Can’t be toggled into a persistent selected state

> [image: A 3-item list where each item is a single tappable area.]
> Use a single-action list for a primary action, like navigation

###### Multi-action

Multi-action lists can support multiple nested actions within a list item.

The primary action should take up the majority of the space in the leading and content positions.

Place secondary actions, like a bookmark or menu, in the trailing position.

Limit trailing actions to two or three.

More on multi-action accessibility (https://m3.material.io/m3/pages/lists/accessibility#b69b89a9-7ca0-4249-b25b-2d0c85a41dc0)

> [image: A 3-item song list where each item has 2 trailing icon buttons: a bookmark and overflow menu.]
> Place secondary actions in the trailing position of a list item

###### Non-interactive

Non-interactive lists can organize information in a scannable way. They don’t perform any actions and can’t be selected.

> [image: A 3-item non-interactive list showing a historic timeline of space travel.]
> Use non-interactive lists to make information easy to scan

##### List interactions

###### Expand & collapse

List items containing other list items can expand and collapse in a folder-like manner, to reveal or hide content. 

Tapping a list item expands it vertically across the entire screen using a container transform transition pattern.

> [video: On a to do list, an item expands, revealing nested child items.]
> To expand a list item, display a parent-child transition

###### Swipe

On Android, list items can reveal buttons on swipe. Use a mix of button styles for visual interest and hierarchy.  

The primary action must be the final end-aligned option. A full swipe triggers this action, clearing the list item and all other actions off-screen. 

Swipeable list items should include alternative ways to access hidden actions, such as a more icon.

More on swipe accessibility (https://m3.material.io/m3/pages/lists/accessibility#32f5115c-b15e-4af6-8c1a-4807bee2bf7a)

> [image: List of recipes with “Fresh baked breads” swiped to reveal a archive icon.]
> When a list item is swiped, it can be archived or reveal more actions

## Accessibility

#### Use cases

People should be able to do the following with assistive technology:

- Navigate to a list item 
- Select a list item

#### Indicate selection with more than color

To make selected items clear for everyone, don't rely on color as the only visual cue.   

Use an additional indicator that an item is selected such as:

- Radio buttons or checkboxes
- Leading or trailing icons
- A visual style not related to color, like underlined text

> [image: A selected list item with a colored background, and a check as the leading icon.]
> Use two visual cues to show a list item is selected, like a leading checkmark and filled color

#### Interaction & style

##### Touch

When a person taps on a list item, a touch ripple appears, indicating interaction feedback.

> [video: A 3-item list shows a touch ripple animation as the second item is tapped and selected.]
> A ripple appears when a person taps on a list item to select it

##### Cursor

When hovered, the hover state provides a visual cue that a list item is interactive.

> [image: A list with the second item visually altered while hovered over, with a cursor and darker fill.]
> Cursor: Hover

> [image: Selected list item with cursor, colored fill, and checked box.]
> Cursor: Selected

##### Keyboard & switch

When a person tabs to a single-action list, a focus indicator appears, providing a visual cue that the first list item is now focused and action can be taken.

When a person interacts with the focused list item via **Space** or **Enter**, the action is performed.

> [video: A focus indicator appears on the first item of a 3-item list, which is then selected.]
> **Tab** key navigates to the list. **Space** or **Enter** keys activate items.

##### Swipe

List items that can be swiped should include alternative ways to access hidden actions, such as a **more** icon.   

Swipe alternatives can be:

- Single tap
- Double tap
- Long press
- Other single-point interactions

> [image: A list item has a “more” button selected to reveal additional actions.]
> List items can reveal more actions from swiping or using an accessible secondary action such as a double tap

#### Focus

##### Single-action lists

The first element in a list should always receive focus, unless the list has a selected element. In that case, focus should go to the selected list item instead.

After an element is focused, a person should be able to navigate within the list using arrow keys.

> [image: The first list item is automatically focused.]
> **Tab **key focuses on the first item or the selected item

> [image: A second list item focused using an arrow key.]
> **Arrow **keys navigate up and down through list items

All list items must be able to be activated using the **Space** or **Enter** key.  

More on single-action lists (https://m3.material.io/m3/pages/lists/guidelines#3e45f939-457a-44a8-8551-a2354c521d26)

> [image: List item with focus indicator and filled checkbox, selected using the Space or Enter key.]
> **Space** or **Enter** keys activate an element in a list

##### Multi-action lists

Multi-action list items contain a primary action and at least one secondary action.  

The list item as a whole isn't selectable; only the individual actions are.

 A person should be able to use a keyboard to:

- **Tab** to the list item, which focuses the first element
- Move between between all focusable elements in the list using the  arrow keys
- Activate a focused element using **Space** or **Enter**   

More on multi-action lists (https://m3.material.io/m3/pages/lists/guidelines#db85439b-0e67-43b0-a2dc-61395738af64)

> [image: The first element in a multi-action list is focused automatically.]
> **Tab** brings the focus to the first action

> [image: The list action, a bookmark, is focused using the Down or Right arrow.]
> **Down** and **Right** arrow keys move focus to the next action of the list item, or to the first action in the next item

> [image: A trailing bookmark icon is focused in the second list item.]
> **Up** and **Left** arrow keys move focus to the previous action of the list item

> [image: Label text and supporting text of the second list item is in focus using the Up or Left arrow.]
> If the focus is on a list item’s first action, the **Up** and **Left** arrows move focus back to the last action of the previous item

> [image: The Space or Enter key activates an overflow menu on a list item.]
> The **Space** or **Enter** key activates a selected action in a list

#### Keyboard navigation

| **Keys** | **Actions** |
|---|---|
| **Tab** | To move focus to the first list item, last list item, or outside of the list component |
| Down and right arrow keys | Moves to the next element in the list; if the focused element is the last in the list, it wraps back to the top of the list |
| Up and left arrow keys | Moves to the previous element in the list; if the focused element is the first in the list, it wraps back to the bottom of the list |
| **Space** or **Enter** | To select a list item not yet selected |

#### Labeling elements

Accessibility labels are used with assistive devices like screen readers.

The accessibility label for a list item is typically the same as the **label text** and **supporting text**.

Some labels, roles, and states are dependent on platform (https://m3.material.io/m3/pages/lists/accessibility#09e32b7d-78a1-45c1-be12-4c6646cfe1d1).

> [image: List item selected to show label of “Bread, sourdough or wheat”.]
> A list item’s **label text** and **supporting text** is used for its accessibility label

##### Platform-specific labels

###### Single-select lists

| **Trait** | **Web** | **Android Views (MDC-Android)** | **Jetpack Compose** |
|---|---|---|---|
| Aria label | Container label: Should describe selection type List item: Should match the visible label text | List item: Should match the visible label text | List item: Should match the visible label text |
| Role | Container: List box List item: Option | List item: Radio button | List item: Radio button |
| State | Selected or Not-selected | Checked or Not-checked | Checked or Not-checked |

###### Multi-select lists

| **Trait** | **Web** | **Android Views (MDC-Android)** | **Jetpack Compose** |
|---|---|---|---|
| Aria label | Container label: Should describe selection type List item: Should match the visible label text | List item: Should match the visible label text | List item: Should match the visible label text |
| Role | Container: List box List item: Option | List item: Checkbox | List item: Checkbox |
| State | Selected or Not-selected | Checked or Not-checked | Checked or Not-checked |

On web, a list container’s accessibility label describes the type of selection that can be made, and the role is **List box**.

> [image: A list container is selected, showing a label of “Select either bread, pita, or rice” and role of “List box.”]
> On web, a list container’s role is **List box**

On Jetpack Compose, the role applies to the list item as a whole.

If a list isn't selectable, the label text is read out without a role.

> [image: A selected list item shows a label of “Bread, sourdough, or wheat” and role of “Checkbox.”]
> When selectable, the role **Checkbox **applies to the entire list item on Jetpack Compose

On Android Views (MDC-Android), components contained within the list should be labeled according to that component’s specific guidelines:

- Checkbox (https://m3.material.io/m3/pages/checkbox/accessibility)
- Radio button (https://m3.material.io/m3/pages/radio-button/accessibility)

> [image: Checkbox of a selected list item shows label of “Bread, sourdough or wheat” and role of “Checkbox.”]
> On Android Views (MDC-Android), the accessibility label and role are applied to the interactive component by default

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.6c818a16475113bd.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### List - Reorder (`md.comp.list.reorder`)

| Token | Value | References |
|---|---|---|
| `md.comp.list.reorder.list-item.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.reorder.list-item.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |

### List - Common (`md.comp.list`)

| Token | Value | References |
|---|---|---|
| `md.comp.list.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.divider.bottom-space` | 0dp | `md.sys.measurement.space0` |
| `md.comp.list.divider.height` | 1dp |  |
| `md.comp.list.divider.leading-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.list.divider.top-space` | 0dp | `md.sys.measurement.space0` |
| `md.comp.list.divider.trailing-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.list.focus.indicator.outline.offset` | -3dp | `md.sys.state.focus-indicator.inner-offset` |
| `md.comp.list.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.list.list-item.between-space` | 12dp | `md.sys.measurement.space150` |
| `md.comp.list.list-item.bottom-space` | 10dp | `md.sys.measurement.space125` |
| `md.comp.list.list-item.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.list.list-item.container.expressive.shape` | corner 4dp | `md.sys.shape.corner.extra-small` |
| `md.comp.list.list-item.container.height` | 56dp |  |
| `md.comp.list.list-item.container.shape` | corner 0dp | `md.sys.shape.corner.none` |
| `md.comp.list.list-item.disabled.container.expressive.shape` | corner 4dp | `md.sys.shape.corner.extra-small` |
| `md.comp.list.list-item.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.disabled.leading-icon.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.disabled.overline.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.disabled.state-layer.opacity` | opacity 0.1 |  |
| `md.comp.list.list-item.disabled.supporting-text.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.disabled.trailing-icon.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.list.list-item.dragged.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.list.list-item.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.list.list-item.focused.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.list.list-item.hovered.container.expressive.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.list.list-item.label-text.line-height` | line height 24sp | `md.sys.typescale.body-large.line-height` |
| `md.comp.list.list-item.label-text.size` | size 16sp | `md.sys.typescale.body-large.size` |
| `md.comp.list.list-item.label-text.type` | type 16sp/24sp w500 / type 16sp/24sp w400 | `md.comp.list.list-item.label-text.font` |
| `md.comp.list.list-item.label-text.weight` | weight 500 / weight 400 | `md.sys.typescale.body-large.weight` |
| `md.comp.list.list-item.large.leading-video.height` | 64dp |  |
| `md.comp.list.list-item.large.leading-video.width` | 114dp |  |
| `md.comp.list.list-item.leading-avatar-label.line-height` | line height 24sp | `md.sys.typescale.title-medium.line-height` |
| `md.comp.list.list-item.leading-avatar-label.size` | size 16sp | `md.sys.typescale.title-medium.size` |
| `md.comp.list.list-item.leading-avatar-label.type` | type 16sp/24sp w700 / type 16sp/24sp w500 | `md.comp.list.list-item.leading-avatar-label.font` |
| `md.comp.list.list-item.leading-avatar-label.weight` | weight 700 / weight 500 | `md.sys.typescale.title-medium.weight` |
| `md.comp.list.list-item.leading-avatar.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.list.list-item.leading-avatar.size` | 40dp |  |
| `md.comp.list.list-item.leading-icon.expressive.size` | 20dp |  |
| `md.comp.list.list-item.leading-icon.size` | 24dp |  |
| `md.comp.list.list-item.leading-image.expressive.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.list.list-item.leading-image.height` | 56dp |  |
| `md.comp.list.list-item.leading-image.shape` | corner 0dp | `md.sys.shape.corner.none` |
| `md.comp.list.list-item.leading-image.width` | 56dp |  |
| `md.comp.list.list-item.leading-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.list.list-item.leading-video.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.list.list-item.leading-video.width` | 100dp |  |
| `md.comp.list.list-item.one-line.container.height` | 56dp |  |
| `md.comp.list.list-item.overline.line-height` | line height 16sp | `md.sys.typescale.label-small.line-height` |
| `md.comp.list.list-item.overline.size` | size 11sp | `md.sys.typescale.label-small.size` |
| `md.comp.list.list-item.overline.type` | type 11sp/16sp w700 / type 11sp/16sp w500 | `md.comp.list.list-item.overline.font` |
| `md.comp.list.list-item.overline.weight` | weight 700 / weight 500 | `md.sys.typescale.label-small.weight` |
| `md.comp.list.list-item.pressed.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.list.list-item.selected.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.disabled.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.disabled.container.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.leading-icon.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.overline.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.state-layer.opacity` | opacity 0.1 |  |
| `md.comp.list.list-item.selected.disabled.supporting-text.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.trailing-icon.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.disabled.trailing-supporting-text.opacity` | opacity 0.38 |  |
| `md.comp.list.list-item.selected.dragged.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.list.list-item.selected.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.list.list-item.selected.focused.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.list.list-item.selected.hovered.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.pressed.container.expressive.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.list-item.selected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.list.list-item.small.leading-video.height` | 56dp |  |
| `md.comp.list.list-item.small.leading-video.width` | 100dp |  |
| `md.comp.list.list-item.supporting-text.line-height` | line height 20sp | `md.sys.typescale.body-medium.line-height` |
| `md.comp.list.list-item.supporting-text.size` | size 14sp | `md.sys.typescale.body-medium.size` |
| `md.comp.list.list-item.supporting-text.type` | type 14sp/20sp w500 / type 14sp/20sp w400 | `md.comp.list.list-item.supporting-text.font` |
| `md.comp.list.list-item.supporting-text.weight` | weight 500 / weight 400 | `md.sys.typescale.body-medium.weight` |
| `md.comp.list.list-item.three-line.container.height` | 88dp |  |
| `md.comp.list.list-item.top-space` | 10dp | `md.sys.measurement.space125` |
| `md.comp.list.list-item.trailing-icon.expressive.size` | 20dp |  |
| `md.comp.list.list-item.trailing-icon.size` | 24dp |  |
| `md.comp.list.list-item.trailing-space` | 16dp | `md.sys.measurement.space200` |
| `md.comp.list.list-item.trailing-supporting-text.line-height` | line height 16sp | `md.sys.typescale.label-small.line-height` |
| `md.comp.list.list-item.trailing-supporting-text.size` | size 11sp | `md.sys.typescale.label-small.size` |
| `md.comp.list.list-item.trailing-supporting-text.type` | type 11sp/16sp w700 / type 11sp/16sp w500 | `md.comp.list.list-item.trailing-supporting-text.font` |
| `md.comp.list.list-item.trailing-supporting-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-small.weight` |
| `md.comp.list.list-item.two-line.container.height` | 72dp |  |
| `md.comp.list.md.comp.list.list-item.one-line.container.height` | 56dp |  |
| `md.comp.list.md.comp.list.list-item.three-line.container.height` | 88dp |  |
| `md.comp.list.md.comp.list.list-item.two-line.container.height` | 72dp |  |
| `md.comp.list.segmented.gap` | 2dp | `md.sys.measurement.space25` |

### List - Expand (`md.comp.list.expand`)

| Token | Value | References |
|---|---|---|
| `md.comp.list.expand.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.expand.trailing-icon.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |

### List - Reveal (`md.comp.list.reveal`)

| Token | Value | References |
|---|---|---|
| `md.comp.list.reveal.list-item.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.reveal.list-item.icon-button.action.container.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.list.reveal.list-item.icon-button.container.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.list.reveal.list-item.segmented.container.shape` | corner 16dp | `md.sys.shape.corner.large` |

