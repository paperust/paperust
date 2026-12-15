# Chips

- Source: https://m3.material.io/components/chips
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/592d28d0-0c82-4642-a203-556b1e0581b0.json
- Page updated (per site data): 2026-12-08T07:00:14.685Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Use chips to allow user input or to filter information
- Two expressive variants: filter and input
- Four baseline variants: filter, input, assist, and suggestion
- Elevation configuration can be used to provide more visual separation

> [image: 2 expressive chip variants, filter and input, in 2 UIs.]
> Filter and input chips feature updated color and corner radii

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/0c68159e11eed87a - token table not captured]

#### M3 Expressive update

The expressive update changed the shape and color of filter and input chips, and recommends migrating assist and suggestion chips to buttons. More on M3 Expressive (https://m3.material.io/blog/building-with-m3-expressive)

starNote:Expressive is known as vibrant in Compose code.

**Aug 2026**

Variants

- Updated **filter chips** and **input chips** with expressive styles
- People chips are fully rounded in selected and unselected states
- **Assist chips** and **suggestion chips** are recommended to become XS buttons, with square and outlined or elevated styling

Expressive styles:

- Unselected corner radii is 12dp
- Selected state is fully rounded
- For filter, assist, and suggestion: Icon color uses **on surface variant** instead of **primary **
- For assist and suggestion: Label text uses **on surface variant** instead of **on surface**

> [image: Chart showing assist and suggestion chips becoming buttons. Input and filter chips gain expressive corners and color.]
> Only **filter chips** and **input chips** are used in expressive

#### Previous updates

##### Stroke color softened to improve hierarchy

**Aug 2024**

Updated stroke color from **outline** to **outline variant**.

> [image: A chip with a clear outline is now a chip with a subtle outline.]
> The stroke color was softened to improve visual hierarchy between chips and buttons

#### Differences from M2 to M3 baseline

- Color: New color mappings and compatibility with dynamic color
- Shape: Rounded rectangle
- Variants: Action chips have been separated into assist chips and suggestion chips. Choice chips are now a subset of filter chips.

> [image: M2 chip variants.]
> M2: Variants of chips are input, choice, filter, and action chips

> [image: M3 chip variants.]
> M3: Variants of chips updated to assist, filter, input, and suggestion chips

##### People chips

People chips are the smallest representation of a person that contains rich info and actions.

> [image: People chip with round avatar and fully rounded corners.]
> People chips contain a person’s info and actions

## Specs

#### Variants

**Filter** chips and **input** chips have new colors and shapes in the expressive update. **Assist** and **suggestion chips** are no longer recommended, and should be replaced with extra-small buttons.

> [image: 2 expressive chip variants: filter and input.]
> 1. Filter chip
> 2. Input chip

##### Baseline variants: Filter, suggestion, assist, & input chips

Baseline chips are still available to use, but don’t have the latest color update and corner shapes. Jump to baseline chips specs (https://m3.material.io/m3/pages/chips/specs#0712b915-5d5b-4c1e-a023-ab28519003ad)

> [image: 4 baseline chip variants: assist, filter, input, and suggestion.]
> Baseline chips don’t have a fully rounded selection state and lack expressive’s color update

| **Variant** | **M3** | **M3 Expressive** |
|---|---|---|
| Input chip | Available | Available |
| Filter chips | Available | Available |
| Assist chips | Available | Not recommended. Use XS button |
| Suggestion chips | Available | Not recommended. Use XS button |

#### Configurations

##### Filter chip: elevated or outlined

> [image: Elevated configurations for an expressive filter chip, offering slight contrast between container and background.]
> 1. Outlined
> 2. Elevated

##### Input chip: default or avatar

The avatar configuration rounds corners and adds a leading image. Use this configuration for people chips.

> [image: Unselected and selected states for an expressive input chip’s default and avatar configurations.]
> 1. Default
> 2. Avatar

| **Category** | **Configuration** | **M3** | **M3 Expressive** |
|---|---|---|---|
| Style | Elevated, outlined | Available | Available |
| Input chip shape | Default, avatar | Available | Available |

#### Tokens & specs

Select a component variant below to see its elements, attributes, tokens, and values. More on design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/484a63be03b01a17 - token table not captured]

#### Anatomy

##### Filter & input chip

> [image: Expressive filter and input chip diagram numbering 4 elements.]
> 1. Container 
> 2. Label text 
> 3. Trailing icon
> 4. Leading icon

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

##### Filter & input chip

> [image: Diagram for expressive filter and input chips numbering 5 color elements.]
> Chip color roles used for light and dark themes:
> 
> 1. Outline variant
> 2. On surface variant
> 3. Secondary container
> 4. On secondary container
> 5. Surface container low (optional for outline)

#### States

States are visual representations used to communicate the status of a component or interactive element. Learn more about interaction states (https://m3.material.io/m3/pages/interaction-states/overview)

##### Filter chip

> [image: 24 expressive filter chips showing combinations of elevated, non-elevated, selected, and non-selected styles, and 6 interaction states.]
> Selected and unselected filter chip states:
> 
> 1. Enabled 
> 2. Disabled 
> 3. Hovered 
> 4. Focused 
> 5. Pressed 
> 6. Dragged

##### Input chip

> [image: 33 expressive input chips illustrating combinations of styles, selection and non-selection, and 6 interaction states.]
> Selected and unselected input chip states:
> 
> 1. Enabled 
> 2. Disabled 
> 3. Hovered 
> 4. Focused 
> 5. Pressed 
> 6. Dragged

#### Measurements

##### Filter chip measurements

> [image: 3 expressive filter chips with measurements for leading, trailing, and no icon.]
> Filter chip padding and size measurements

##### Input chip measurements

People chips are fully rounded in both selected and unselected states.

> [image: 2 expressive input chips with measurements: 1 with a trailing icon only; 1 with an avatar as a leading icon and a trailing icon.]
> Input chip padding and size measurements

##### Multi-action component

Filter and input chips can have multiple actions. Each action's tap target needs to be at least 48x48dp.

For a filter chip:

- Tapping the left target selects the chip
- Tapping the right target reveals more filter options in a menu

> [image: Diagram showing left and right tap targets for a filter chip.]
> Filter chip tap targets allow:
> 
> 1. Selection
> 2. Opening additional filter options

For an input chip:

- Tapping the left target selects the chip and prepares it to be edited or moved
- Tapping the right target, with a **Remove** icon, deletes the chip

> [image: Diagram showing left and right tap targets for an input chip.]
> Input chip tap targets allow:
> 
> 1. Selection
> 2. Deleting the chip

#### Baseline chips

**Assist** and **suggestion** chips are only available in baseline. They’re no longer recommended in M3 Expressive; use extra-small buttons (https://m3.material.io/m3/pages/common-buttons/overview) instead.

##### Tokens & specs

Select a component variant below to see its elements, attributes, tokens, and values.

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/484a63be03b01a17 - token table not captured]

##### Configurations

###### Elevated or outlined

> [image: Elevated configurations for baseline filter chip variants, offering slight contrast between container and background.]
> 1. Assist, filter, and suggestion chip outlined
> 2. Assist, filter, and suggestion chip elevated

###### Input chip: default or avatar

> [image: Unselected and selected states for baseline input chips’ default and avatar configurations.]
> 1. Default
> 2. Avatar

##### Anatomy

###### Suggestion & assist chips

Suggestion and assist chips have the same anatomy in expressive and baseline.

> [image: Baseline assist and suggestion chip diagram numbering 3 elements.]
> 1. Container
> 2. Label text
> 3. Leading icon

##### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

###### Filter chip

> [image: Baseline filter chip diagram numbering 6 color elements.]
> Suggestion chip color roles used for light and dark themes:
> 
> 1. Surface container low (optional for outline)
> 2. On surface variant
> 3. On surface
> 4. Outline variant
> 5. On secondary container
> 6. Secondary container

###### Input chip

> [image: Baseline input chip diagram numbering 7 color elements.]
> Suggestion chip color roles used for light and dark themes:
> 
> 1. Primary
> 2. On surface variant
> 3. Outline variant
> 4. On secondary container
> 5. Primary
> 6. Secondary container
> 7. Surface container low (optional for outline)

###### Assist chip

> [image: Baseline assist chip diagram numbering 4 color elements.]
> Assist chip color roles used for light and dark themes:
> 
> 1. Surface container low (optional for outline)
> 2. On surface
> 3. Outline variant
> 4. Primary

###### Suggestion chip

> [image: Baseline suggestion chip diagram numbering 3 color elements.]
> Suggestion chip color roles used for light and dark themes:
> 
> 1. Outline variant
> 2. Surface container low (optional for outline)
> 3. On surface variant

##### States

States are visual representations used to communicate the status of a component or interactive element. Learn more about interaction states (https://m3.material.io/m3/pages/interaction-states/overview)

###### Assist chip

> [image: 36 baseline assist chips illustrating combinations of styles, selection and non-selection, and 6 interaction states.]
> Regular and elevated assist chip states:
> 
> 1. Enabled 
> 2. Disabled 
> 3. Hovered 
> 4. Focused 
> 5. Pressed 
> 6. Dragged

###### Suggestion chip

> [image: 24 baseline suggestion chips illustrating combinations of styles across 6 interaction states.]
> Regular and elevated suggestion chip states:
> 
> 1. Enabled
> 2. Disabled
> 3. Hovered
> 4. Focused
> 5. Pressed
> 6. Dragged

State specs are in the token module above (https://m3.material.io/m3/pages/chips/specs#0712b915-5d5b-4c1e-a023-ab28519003ad)

##### Measurements

###### Filter chip

> [image: Baseline filter chip measurements, including leading, trailing, and both leading and trailing icons.]
> Filter chip padding and size measurements

| **Attribute** | **Baseline** | **M3 Expressive** |
|---|---|---|
| Padding between elements | 8dp | 4dp |
| Left/right padding with icon | 8dp | 4dp |
| Corner radius | 8dp | 12dp |

###### Input chip

> [image: Baseline input chip, in both default and avatar configurations.]
> Input chip padding and size measurements

| **Attribute** | **Baseline** | **M3 Expressive** |
|---|---|---|
| Right padding for avatar | 8dp | 4dp |
| Space between elements | 8dp | 4dp |
| Corner radius | 8dp (people chips fully rounded) | 12dp |

###### Assist chip

> [image: 3 baseline assist chips with measurements shown for variants with and without a leading icon.]
> Assist chip padding and size measurements

| **Attribute** | **Value** |
|---|---|
| Height | 32dp |
| Shape | 8dp corner radius |
| Icon size | 18dp |
| Vertical label text alignment | Center-aligned |
| Horizontal label text alignment | Start-aligned |
| Left/right padding | 16dp |
| Left/right padding with icon | 8dp |
| Padding between elements | 8dp |

###### Suggestion chip

> [image: 2 baseline suggestion chips with measurements shown for variants with and without a leading icon.]
> Suggestion chip padding and size measurements

| **Attribute** | **Value** |
|---|---|
| Container height | 32dp |
| Container shape | 8dp corner radius |
| Icon size | 18dp |
| Vertical label text alignment | Center-aligned |
| Horizontal label text alignment | Start-aligned |
| Left/right padding without icon | 16dp |
| Left/right padding with icon | 8dp |
| Padding between elements | 8dp |

## Guidelines

> [image: A UI using expressive filter chips to sort restaurants and an email compose UI using expressive input chips for a recipient.]
> There are two expressive variants of chips: filter and input

#### Usage

Chips help people enter information, make selections, or filter content. Use them to help people accomplish their current task faster and easier.

Use buttons for primary choices, like starting or ending tasks. Use chips for secondary choices, like refining results or offering additional options.

> [image: 4 filter chips filtering notes by personal, work, health, and learning.]
> Chips can help narrow down results

##### Choosing a chip

Choose a chip based on its purpose and author:

- For actions, use an assist chip
- To filter results, use a filter chip
- For content generated by a product, use a suggestion chip
- For content generated by a person, use an input chip

> [image: 2 expressive chip variants: filter and input.]
> There are two expressive chip variants:
> 
> 1. Use filter chips to narrow down results
> 2. Use input chips for options generated by a person

##### Filter chips

Filter chips use tags or descriptive words to filter content. They can be a good alternative to button groups, multi-select button groups, or checkboxes when viewing a list or search results.

A leading checkmark icon can be added to the starting edge of the chip to clarify selection.

Write filter chips with nouns that describe the category to **include** in the results. Avoid negative phrases like **Exclude images**.

> [image: 4 filter chips labeled “Docs,” “Slides,” “Sheets,” and “Images” with “Slides” and “Sheets” selected.]
> Filter chips rely on tags or descriptive words to filter content

Tap a chip to select it. Multiple chips can be selected or unselected.

> [image: 6 filter chips representing apartment amenities in a real estate app. 3 selected chips include checkmarks.]
> An checkmark can be added to indicate when a filter chip is selected

> [image: 2 amenities chips and 2 neighborhoods are selected, with chips produced based on previous selections.]
> Filter chip suggestions can dynamically change as a person starts to select filters

Avoid mixing chip set behaviors. All chip sets on a page should be either single-select or multi-select.

> [video: 4 filter chips labeled “Extra soft,” “Soft,” “Medium,” and “Hard.” First, the “Extra soft” chip is selected, then it deselects as the “Medium” chip is selected.]
> Filter chips can be set so that selecting a single chip automatically deselects all other chips in the set

When combined with a menu, the filter chip opens a list of a limited set of selectable options.

Note: Full support for Wiz, with a clear button affordance, is in progress.

> [video: In a trail selector mobile app, a person selects the whole chip to change the menu selection from Walking to Cycling.]
> **Caution:** In compact windows, make sure the whole chip opens the menu. Otherwise, the target area is likely too small to be accessible.

Filter chips can be used with other components, such as search fields and sheets.

> [image: 4 filter chips below a search field.]
> Filter chips can be shown underneath a search field

> [image: Filter chips used as tags in a side sheet on a file application.]
> Use a side sheet to organize many filter chips

Filter chips should be used to present multiple options.

> [image: Single filter chip option of “Apartment” beneath the header “Category.”]
> **Don't:** Avoid using filter chips to present only a single option

##### Input chips

Input chips are usually paired with text fields or search. Text input by a user should be converted into input chips.

> [image: Contacts as 2 input chips in a draft event invite.]
> Input chips transform text based on a person’s input

Input chips should be editable when selected.

> [video: Input chip transformed into a contact in the “To” field of an email draft.]
> Input chips converted from email addresses are editable

> [video: Animation showing selection of chip with Backspace key.]
> Using the **Backspace** key with the cursor before a chip selects the entire chip. The chip can then be deleted when the user taps the **Backspace** key again.

A single field can contain multiple input chips. These chips can be reordered or moved into other fields. This makes it easy to add, rearrange, and remove contacts.

> [image: 2 input chips in the “To” field of an email draft.]
> Multiple input chips can go into one field

> [image: 1 input chip moved from the “To” field to the “CC” field of an email draft.]
> Input chips can be moved from one field to another

Input chips can expand to show more information or options. A container transform transition pattern is used to reveal additional content.

> [video: Contact input chip expands to show multiple email addresses for that contact.]
> Input chips can expand to display contact information

Input chips can work as custom filter chips.

> [image: Input chips for “Bread,” “Lettuce,” and “Cheese” are used to filter.]
> Input chips can be a more flexible way to filter search results, compared to filter chips

##### Chips vs. buttons in expressive

For expressive, replace all assist and suggestion chips with XS buttons. They have a single action, which is easily replaced by a button. More information on baseline (https://m3.material.io/m3/pages/chips/guidelines#8d453d50-8d8e-43aa-9ae3-87ed134d2e64)

Input and filter chips should still be used in expressive. They are both multi-action (https://m3.material.io/m3/pages/chips/specs#4e6e7711-0aa3-449e-8196-4bca8793c4d4), with functionality that can’t be replaced by buttons.

> [image: Assist and suggestion chips becomes XS buttons.]
> Replace single-action chips with XS buttons

##### Trailing icon

On input chips, the trailing icon is required and must be used to remove the chip.

On filter chips, it's optional, and can be used either to open a menu or remove the chip.

Trailing icons must have a 48x48dp target that doesn't interfere with the chip's primary action (select, edit, drag).

The minimum width for multi-action chips is 88dp. This allows the two touch targets to remain accessible while providing adequate spacing for other chips.

> [image: A chip with 88dp min width has 2 touch targets of 48x48dp.]
> Interaction targets for actions like **Edit** or **Close** have a size of 48x48dp. This can be comfortably achieved by setting the minimum container width to 88dp.

##### Leading icon or image (optional)

Chips can contain a leading icon, logo, or circular image. Leading circular images are larger than leading icons, at 24dp rather than 18dp. Use a system icon to help identify a chip's category.

> [image: 2 input chips, one with a leading circular avatar and the other with a leading icon.]
> Chips can contain a logo, icon, or circular image

##### Shadows & elevation

Chip containers can use an elevated configuration if placed on top of an image or dynamic background.

If placed directly on the page, use the outlined configuration instead.

> [image: 3 elevated filter chips above image of tents.]
> When on complicated backgrounds, chip containers can be elevated

> [image: 4 elevated chips above blank background.]
> **Don't:** Chips shouldn't be elevated when placed directly on the page

> [image: Elevated chip in pressed state.]
> **Don't:** Avoid using elevation to indicate a chip's pressed state. Instead, use the visual ripple effect.

##### Label text

Keep labels short. Since chips often scroll horizontally, labels should be 20 characters or fewer to avoid fatigue.

Skip conventional grammar rules, such as articles (find “the” fastest route), to save space.

> [image: Filter chip in maps app labeled “Fastest route.”]
> **Do:** Keep chip labels short

> [image: Filter chip in maps app labeled “Find the fastest route.”]
> **Don't:** Avoid chip labels longer than 20 characters

#### Placement

Keep an 8dp gap between chips, and maintain 48x48dp target sizes.

> [image: Diagram of margins between a set of chips.]
> 1. Margin between chips 
> 2. Margin between each line

Chips should be used in a set. If space is tight, the set can scroll horizontally, otherwise chips should overflow to the next line. Chips should truncate when the full label can't fit on screen.

Chips can be integrated with other components, like input chips in a text or search field.

> [image: 4 input chips wrapping to 2 rows.]
> Input chip sets can wrap to a new row if all chips need to be visible

> [image: 3 input chips horizontally scrolling.]
> Input chip sets can scroll horizontally

> [video: Animation of overflowed chips in a text field.]
> Overflowed chips in a text field should follow the same behavior as regular text. An unfocused text field with overflowed content should display the beginning of the input. Tapping the field snaps the user to the end of the input with the cursor and keyboard active.

##### RTL languages

The trailing icon is always aligned to the end side of the container. It’s placed:

- On the right for left-to-right (LTR) languages, such as English
- On the left for right-to-left (RTL) languages, such as Farsi

> [image: UI in Farsi with right-aligned text and trailing icons on left.]
> Place the trailing icon on the left for a RTL language like Farsi

#### Assist chips (baseline)

Assist chips represent smart or automated actions that can span multiple apps, such as opening a calendar event from the home screen. Assist chips function as though the person asked an assistant to complete the action. They should appear dynamically and contextually in a UI.

In expressive, replace assist chips with XS buttons. As they are single-action, they can’t be toggled, and have no selection state.

> [image: 2 assist chips labeled “Add to my itinerary” and “12 mins from hotel” on map screen about Los Cantantes.]
> The text in most assist chips begins with a short verb, like **Get** or **Add**

> [image: 2 assist chips labeled “Event location” and “Chat” on phone lock screen.]
> An assist chip can surface supplemental information like a calendar event, as well as provide contextual actions

> [image: Assist chip transformed into time picker with radio buttons.]
> During an interaction, assist chips can transform into modals, transition into full-screen views of new content, or readjust to display more results inline

Assist chips can trigger an action or show progress and confirmation.

Write assist chips like buttons: start with a verb. Adjust text dynamically if the state changes, like **Save** to **Saved**.

> [video: Assist chip to “share with Ping” generates means to share over chat, email, and video.]
> Tapping an assist chip triggers a contextual action

> [video: Assist chip showing confirmation upon selection.]
> Assist chips can show progress and confirmation feedback

Assist chips are displayed after primary content, such as below a card or persistently at the bottom of a screen.

> [image: 3 assist chips labeled “Turn on lights,” “Set alarm,” and "Close blinds" on "Welcome home" screen.]
> Assist chips should be shown underneath primary content

#### Suggestion chips (baseline)

Suggestion chips help narrow a person’s intent by presenting dynamically-generated suggestions, such as possible responses or search filters.

Write suggestion chips as nouns or short phrases, depending on context. Avoid exceeding 20 characters when possible.

In expressive, replace suggestion chips with XS buttons. As they are single-action, they can’t be toggled, and have no selection state.

> [image: 3 suggestion chips offering ID options in a photo-recognition app.]
> The text labels within suggestion chips are most often nouns or short phrases

> [image: 3 suggestion chips with automated reply options in a chat app.]
> Suggestion chips can offer quick-reply options in a chat or email app

> [image: 2 visible suggestion chips with search options “What song is this?” and “What are the lyrics?”]
> A suggestion chip can help the user start a search

## Accessibility

#### Use cases

People should be able to do the following with assistive technology:

- Use a chip to perform an action
- Navigate to a chip
- Activate a chip

#### Interaction & style

The chip label needs at least 3:1 contrast with the background.

> [image: UI with chip label that passes 3:1 contrast.]
> High contrast helps differentiate chips clustered together

##### Reflow methods

When there are too many chips to fit on one row, provide a way to display them all at once and avoid scrolling.  

**Reflow method:** Use a button as a leading element to reflow the horizontal set. This should shift down the content below and make room for all chips to show.

> [video: Selecting a filter chip pushes chips previously reachable only by scroll below, making them all visible.]
> The **Show all** button is used to reflow the set, displaying all chips at once and pushing down the content below

**Menu method:** Create a leading button to preview all chip categories in a menu. Use this option to avoid shifting the position of the content below.

> [video: Selecting a filter button produces a menu displaying all previously hidden categories.]
> The **Show all** leading button shows a menu of chip options, keeping the place of content below

##### Avoid applying density by default

Don't apply density to chips by default — this lowers their targets below the standard 48x48 CSS pixels. Instead, provide a way to choose a higher density, like selecting a denser layout or changing the theme.

To ensure that this density setting can be easily reverted when it's active, keep all the targets to change it at minimum 48x48 CSS pixels each.

#### Keyboard navigation

| Keys | Actions |
|---|---|
| **Tab** | Moves focus to an enabled chip or chip set |
| **Space** or **Enter** | Activates, selects, or deselects the focused chip |
| **Backspace** or **Delete** | Removes currently focused input chip |
| **Arrows** | Moves focus between chips |

#### Labeling elements

The accessibility label for a chip is the chip's label text. Additional actions, like **Remove**, are labeled separately.

Chips should use a **Button** role, with the exception of single-select chips, which should use a **Radio button** role.

> [image: Accessibility label for a chip is the same as the label text: “Hard.”]
> The role for single-select chips is **Radio button**

##### Selection

**Space** or **Enter** toggles selection on the focused chip.

- Single-select chip sets: Only one chip can be selected at a time. Selecting another chip from the set deselects the current one.
- Multi-select chip sets: Multiple chips can be selected at once from the group. They must be focused, and selected, one at a time.

> [image: A multi-select chip for “Slides” has an accessibility label of “Slides” and role of “Button.”]
> While multiple chips can be selected, only one can be in focus

##### Input chip remove action

There are two ways to remove an input chip:

- Focus and select the trailing close chip.
- Press the **Delete** key to remove the entire chip.

> [image: A focused remove action within a chip.]
> Focus and select the trailing close icon as a second way to delete input chips

##### Showing chip interactivity

Material requires that chips use a secondary indicator to show that they are interactive in context, allowing users with low vision and cognitive disabilities to see them.

Use one of the following methods: 

- Add a label before the chip group suggesting interaction, such as **Select type**

> [image: Label saying “Select type” above a series of chips, with “Extra soft” selected.]
> Labels introducing a chip group can indicate that they are selectable

- Provide interactive page context, such as **Filter results**, indicating chips can be selected to narrow results

> [image: Page context saying “Filter results” above chips listing different categories.]
> Page context can indicate how search results will be narrowed by selecting chips

- Use the **outline** color role, instead of **outline variant**, to ensure a minimum 3:1 contrast
- Include an interactive chip label, such as **Turn on lights**, or leading icon

> [image: Chips using darker outline to enhance contrast.]
> Chips can show they are interactive with a darker outline color stroke

> [image: A chip labeled “Turn on lights” with a leading icon related to lights.]
> Chips can also use a leading icon or label to show interactivity

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.484a63be03b01a17.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Chips (`md.comp.chips`)

| Token | Value | References |
|---|---|---|
| `md.comp.chips.avatar.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.chips.avatar.size` | 24dp |  |
| `md.comp.chips.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.chips.container.height` | 32dp |  |
| `md.comp.chips.disabled.avatar.opacity` | opacity 0.38 | `md.sys.state.disabled.state-layer-opacity` |
| `md.comp.chips.disabled.label-text.opacity` | opacity 0.38 | `md.sys.state.disabled.state-layer-opacity` |
| `md.comp.chips.disabled.leading-icon.opacity` | opacity 0.38 | `md.sys.state.disabled.state-layer-opacity` |
| `md.comp.chips.disabled.trailing-icon.opacity` | opacity 0.38 | `md.sys.state.disabled.state-layer-opacity` |
| `md.comp.chips.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.chips.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.chips.filter.elevated.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.chips.filter.elevated.hovered.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.chips.filter.elevated.unselected.outline.width` | 0dp |  |
| `md.comp.chips.filter.padding.leading` | 16dp | `md.sys.measurement.space200` |
| `md.comp.chips.filter.padding.trailing` | 16dp | `md.sys.measurement.space200` |
| `md.comp.chips.focused.indicator.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.chips.focused.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.chips.focused.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.chips.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.chips.gap.horizontal` | 4dp | `md.sys.measurement.space50` |
| `md.comp.chips.height` | 32dp |  |
| `md.comp.chips.hovered.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.chips.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.chips.input.padding.leading` | 12dp | `md.sys.measurement.space150` |
| `md.comp.chips.input.padding.trailing` | 12dp | `md.sys.measurement.space150` |
| `md.comp.chips.input.with-avatar.padding.leading` | 4dp | `md.sys.measurement.space50` |
| `md.comp.chips.input.with-avatar.unselected.container.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.chips.label-text` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.sys.typescale.label-large` |
| `md.comp.chips.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.sys.typescale.label-large` |
| `md.comp.chips.leading-icon.size` | 18dp |  |
| `md.comp.chips.padding.bottom` | 6dp | `md.sys.measurement.space75` |
| `md.comp.chips.padding.top` | 6dp | `md.sys.measurement.space75` |
| `md.comp.chips.padding.vertical` | 6dp | `md.sys.measurement.space75` |
| `md.comp.chips.pressed.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.chips.pressed.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.chips.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.chips.selected.container.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.chips.selected.disabled.container.opacity` | opacity 0.1 |  |
| `md.comp.chips.selected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.chips.selected.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.chips.selected.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.chips.selected.outline.width` | 0dp |  |
| `md.comp.chips.selected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.chips.selected.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.chips.state-layer.opacity` | opacity 0 |  |
| `md.comp.chips.trailing-icon.size` | 18dp |  |
| `md.comp.chips.unselected.container.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.chips.unselected.disabled.outline.opacity` | opacity 0.1 |  |
| `md.comp.chips.unselected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.chips.unselected.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.chips.unselected.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.chips.unselected.outline.width` | 1dp |  |
| `md.comp.chips.unselected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.chips.unselected.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.chips.with-avatar.padding.leading` | 4dp | `md.sys.measurement.space50` |
| `md.comp.chips.with-leading-icon.padding.leading` | 8dp | `md.sys.measurement.space100` |
| `md.comp.chips.with-trailing-icon.padding.trailing` | 8dp | `md.sys.measurement.space100` |

### Chip - Suggestion (`md.comp.suggestion-chip`)

| Token | Value | References |
|---|---|---|
| `md.comp.suggestion-chip.container.height` | 32dp |  |
| `md.comp.suggestion-chip.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.suggestion-chip.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.suggestion-chip.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.suggestion-chip.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.suggestion-chip.elevated.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.suggestion-chip.elevated.disabled.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.suggestion-chip.elevated.disabled.container.opacity` | opacity 0.12 |  |
| `md.comp.suggestion-chip.elevated.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.suggestion-chip.elevated.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.suggestion-chip.elevated.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.suggestion-chip.flat.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.suggestion-chip.flat.disabled.outline.opacity` | opacity 0.12 |  |
| `md.comp.suggestion-chip.flat.outline.width` | 1dp |  |
| `md.comp.suggestion-chip.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.suggestion-chip.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.suggestion-chip.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.suggestion-chip.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.suggestion-chip.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.suggestion-chip.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.suggestion-chip.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.suggestion-chip.label-text.font` |
| `md.comp.suggestion-chip.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.suggestion-chip.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.suggestion-chip.with-leading-icon.disabled.leading-icon.opacity` | opacity 0.38 |  |
| `md.comp.suggestion-chip.with-leading-icon.leading-icon.size` | 18dp |  |

### Chip - Assist (`md.comp.assist-chip`)

| Token | Value | References |
|---|---|---|
| `md.comp.assist-chip.container.height` | 32dp |  |
| `md.comp.assist-chip.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.assist-chip.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.assist-chip.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.assist-chip.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.assist-chip.elevated.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.assist-chip.elevated.disabled.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.assist-chip.elevated.disabled.container.opacity` | opacity 0.12 |  |
| `md.comp.assist-chip.elevated.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.assist-chip.elevated.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.assist-chip.elevated.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.assist-chip.flat.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.assist-chip.flat.disabled.outline.opacity` | opacity 0.12 |  |
| `md.comp.assist-chip.flat.outline.width` | 1dp |  |
| `md.comp.assist-chip.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.assist-chip.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.assist-chip.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.assist-chip.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.assist-chip.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.assist-chip.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.assist-chip.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.assist-chip.label-text.font` |
| `md.comp.assist-chip.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.assist-chip.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.assist-chip.with-icon.disabled.icon.opacity` | opacity 0.38 |  |
| `md.comp.assist-chip.with-icon.icon.size` | 18dp |  |

### Chip - Filter (`md.comp.filter-chip`)

| Token | Value | References |
|---|---|---|
| `md.comp.filter-chip.container.height` | 32dp |  |
| `md.comp.filter-chip.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.filter-chip.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.filter-chip.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.filter-chip.elevated.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.filter-chip.elevated.disabled.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.elevated.disabled.container.opacity` | opacity 0.12 |  |
| `md.comp.filter-chip.elevated.focus.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.filter-chip.elevated.hover.container.elevation` | elevation 3dp | `md.sys.elevation.level2` |
| `md.comp.filter-chip.elevated.pressed.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.filter-chip.flat.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.flat.disabled.selected.container.opacity` | opacity 0.12 |  |
| `md.comp.filter-chip.flat.disabled.unselected.outline.opacity` | opacity 0.12 |  |
| `md.comp.filter-chip.flat.selected.focus.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.flat.selected.hover.container.elevation` | elevation 1dp | `md.sys.elevation.level1` |
| `md.comp.filter-chip.flat.selected.outline.width` | 0dp |  |
| `md.comp.filter-chip.flat.selected.pressed.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.flat.unselected.focus.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.flat.unselected.hover.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.flat.unselected.outline.width` | 1dp |  |
| `md.comp.filter-chip.flat.unselected.pressed.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.filter-chip.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.filter-chip.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.filter-chip.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.filter-chip.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.filter-chip.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.filter-chip.label-text.font` |
| `md.comp.filter-chip.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.filter-chip.selected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.filter-chip.selected.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.filter-chip.selected.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.filter-chip.selected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.filter-chip.unselected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.filter-chip.unselected.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.filter-chip.unselected.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.filter-chip.unselected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.filter-chip.with-icon.disabled.icon.opacity` | opacity 0.38 |  |
| `md.comp.filter-chip.with-icon.icon.size` | 18dp |  |
| `md.comp.filter-chip.with-leading-icon.disabled.leading-icon.opacity` | opacity 0.38 |  |
| `md.comp.filter-chip.with-trailing-icon.disabled.trailing-icon.opacity` | opacity 0.38 |  |

### Chip - Input (`md.comp.input-chip`)

| Token | Value | References |
|---|---|---|
| `md.comp.input-chip.container.elevation` | elevation 0dp | `md.sys.elevation.level0` |
| `md.comp.input-chip.container.height` | 32dp |  |
| `md.comp.input-chip.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.input-chip.disabled.label-text.opacity` | opacity 0.38 |  |
| `md.comp.input-chip.disabled.outline.opacity` | opacity 0.12 |  |
| `md.comp.input-chip.disabled.selected.container.opacity` | opacity 0.12 |  |
| `md.comp.input-chip.disabled.unselected.outline.opacity` | opacity 0.12 |  |
| `md.comp.input-chip.dragged.container.elevation` | elevation 8dp | `md.sys.elevation.level4` |
| `md.comp.input-chip.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.input-chip.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.input-chip.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.input-chip.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.input-chip.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.input-chip.label-text.line-height` | line height 20sp | `md.sys.typescale.label-large.line-height` |
| `md.comp.input-chip.label-text.size` | size 14sp | `md.sys.typescale.label-large.size` |
| `md.comp.input-chip.label-text.type` | type 14sp/20sp w700 / type 14sp/20sp w500 | `md.comp.input-chip.label-text.font` |
| `md.comp.input-chip.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.label-large.weight` |
| `md.comp.input-chip.outline.width` | 1dp |  |
| `md.comp.input-chip.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.input-chip.selected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.input-chip.selected.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.input-chip.selected.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.input-chip.selected.outline.width` | 0dp |  |
| `md.comp.input-chip.selected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.input-chip.unselected.dragged.state-layer.opacity` | opacity 0.16 | `md.sys.state.dragged.state-layer-opacity` |
| `md.comp.input-chip.unselected.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.input-chip.unselected.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.input-chip.unselected.outline.width` | 1dp |  |
| `md.comp.input-chip.unselected.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.input-chip.with-avatar.avatar.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.input-chip.with-avatar.avatar.size` | 24dp |  |
| `md.comp.input-chip.with-avatar.disabled.avatar.opacity` | opacity 0.38 |  |
| `md.comp.input-chip.with-leading-icon.disabled.leading-icon.opacity` | opacity 0.38 |  |
| `md.comp.input-chip.with-leading-icon.leading-icon.size` | 18dp |  |
| `md.comp.input-chip.with-trailing-icon.disabled.trailing-icon.opacity` | opacity 0.38 |  |
| `md.comp.input-chip.with-trailing-icon.trailing-icon.size` | 18dp |  |

