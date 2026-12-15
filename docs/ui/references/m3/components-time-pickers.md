# Time pickers

- Source: https://m3.material.io/components/time-pickers
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/ec8e6da4-b726-403d-bab7-3fb660b6ef86.json
- Page updated (per site data): 2026-11-23T18:47:41.448Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

## Overview

- Time pickers can be placed on a page, embedded directly within lists and sheets, or presented as modals
- Use **scroll pickers** inline, **dial pickers** in a modal, and have an option to swap these to **input pickers** for text input
- Can adapt to 12-hour and 24-hour time, horizontal or vertical orientations
- Only use for selecting hours and minutes
- Make sure time can easily be selected on a mobile device

> [image: A scroll time picker, with the ability to select day of the week, next to a 12-hour dial time picker.]
> Time selection can be paired with day of the week and accessed through multiple inputs

#### Availability & resources

> [data module: STATUS_TABLE designSystems/030656e0a1083ef1/components/5cae57e703105f6a - token table not captured]

#### M3 Expressive update

The expressive update added the scroll time picker variant, updated shapes, and updated color styling to all variants. More on M3 Expressive (https://m3.material.io/blog/building-with-m3-expressive)

starNote:In Jetpack Compose, the Expressive styling is called "vibrant"

**Oct 2026**

Variants and naming

- Added **scroll time picker**
- Updated **input time picker** and **dial time picker** with expressive styles

Expressive styles

- Higher contrast on hour and minute fields, and dial selector
- Expressive button shape, color, and behavior for AM and PM buttons
- Removed **select time** label

> [image: Expressive variants for time picker: scroll, input, and dial.]
> The expressive update added **scroll time pickers**, and updated **input** and **dial time pickers**

#### Differences from M2 to M3 baseline

- Color: New color mappings and compatibility with dynamic color

> [image: Time picker’s old color mappings. The selected hour of 7 and AM text is purple, on a purple background.]
> M2: Time pickers had different color mappings

> [image: Time picker's new color mappings. The selected hour of 7 and AM text is black, with different background colors.]
> M3: Time pickers have new color mappings compatible with dynamic color

## Specs

#### Expressive variants

Scroll time picker was added in the expressive update. Input and dial time pickers have updated visuals.

> [image: Three expressive variants: scroll, input, and dial time pickers.]
> 1. Scroll time picker
> 2. Input time picker
> 3. Dial time picker

#### Baseline variants

Baseline variants for input time picker and dial time picker are no longer recommended. Jump to baseline time picker specs (https://m3.material.io/m3/pages/time-pickers/specs#298a79d2-01ae-42ac-bbf0-ec89cecd7d6e)

> [image: Baseline versions of input and dial time picker.]
> Baseline time pickers are no longer recommended:
> 1. Input time picker
> 2. Dial time picker

| Variant | M3 | M3 Expressive |
|---|---|---|
| Scroll time picker | -- | Available |
| Input time picker | Available | Available |
| Dial time picker | Available | Available |

#### Configurations

##### Behavior: Inline or modal

Expressive scroll and input time pickers can be placed inline with page content. Baseline input time pickers are only available as modal.

###### Scroll time picker

> [image: Inline and modal scroll time pickers. Modal has text buttons for OK and Cancel.]
> 1. Inline
> 2. Modal

###### Input time picker

> [image: Inline and modal input time pickers. Modal has text buttons for OK and Cancel.]
> 1. Inline
> 2. Modal

###### Dial orientation: horizontal or vertical

> [image: Comparing vertical and horizontal dial time pickers.]
> 1. Vertical layout (default on mobile)
> 2. Horizontal layout

###### Time length: 12-hour or 24-hour

24-hour time pickers don’t have the AM or PM buttons, so are have a smaller width when modal. Dial time pickers have an outer dial for 0 to 11, and an inner dial for 12 to 23.

###### Scroll time picker

> [image: 2 24-hour scroll time pickers with vertical and horizontal layouts.]
> 1. Inline
> 2. Modal

###### Dial time picker

> [image: 2 24-hour dial time pickers with vertical and horizontal layouts.]
> 1. 24h dial in vertical layout (default on mobile)
> 2. 24h dial in horizontal layout

###### Input time picker

> [image: 12-hour and 24-hour input time pickers.]
> 1. Inline
> 2. Modal

| Category | Configuration | M3 | M3 Expressive |
|---|---|---|---|
| Behavior | Inline | Available (input only) | Available (input & scroll only) |
|  | Modal | Available | Available |
| Time length | 12-hour, 24-hour | Available | Available |
| Dial orientation | Horizontal, vertical | Available | Available |

#### Tokens & specs

Select a component variant below to see its elements, attributes, tokens, and their values. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/39f4b152dd9bd292 - token table not captured]

#### Anatomy

##### Scroll time picker

> [image: Diagram identifying the 4 elements of a scroll time picker.]
> 1. Scroll field
> 2. Separator
> 3. Period selector
> 4. Input mode toggle

##### Input & dial time picker

> [image: Diagram identifying the 13 elements of a dial and input time picker.]
> 1. Scroll field
> 2. Selected active value
> 3. Separator
> 4. Container
> 5. Toggle label button
> 6. Period selector label text
> 7. Clock dial selector center
> 8. Clock dial selector track
> 9. Text buttons
> 10. Icon button
> 11. Clock dial selector container
> 12. Clock dial label text
> 13. Clock dial container

#### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

##### Scroll time picker color

> [image: Side-by-side light and dark diagrams identifying the 9 different color elements of a scroll time picker.]
> Scroll time picker color roles used for light and dark themes:
> 
> 1. Surface container lowest
> 2. On surface
> 3. On surface
> 4. Outline
> 5. Primary container
> 6. On primary container
> 7. Surface container lowest
> 8. On surface variant
> 9. On surface variant

##### Dial & input time picker  color

> [image: Side-by-side light and dark themed diagrams identifying the 13 different color elements of a dial and input time picker.]
> Dial and input time picker color roles used for light and dark themes:
> 
> 1. Primary
> 2. Primary
> 3. On surface
> 4. Surface container lowest
> 5. Primary container
> 6. On primary container
> 7. Surface container lowest
> 8. On surface variant
> 9. Surface container lowest
> 10. On surface
> 11. Primary
> 12. On surface variant
> 13. Primary

#### States

> [image: Digram showing the 4 interactive states of a time picker, in both light theme and dark theme.]
> States for scroll (default), text input, and AM/PM buttons:
> 
> 1. Enabled
> 2. Hovered
> 3. Focused
> 4. Pressed
> 5. Disabled
> 6. Error

> [image: Digram showing the 3 interactive states of a time picker’s clock dials, in both light and dark theme.]
> States for clock dials:
> 
> 1. Enabled
> 2. Hovered
> 3. Focused

#### Measurements

##### Inline time picker (input & scroll)

> [image: Diagram of scroll time picker measurements.]
> Scroll time picker padding and size measurements

##### Modal time picker (input & scroll)

> [image: Diagram of input time picker measurements.]
> Input time picker padding and size measurements

##### Dial time picker (vertical)

> [image: Diagram of vertical dial time picker measurements.]
> Vertical dial time picker padding and size measurements

##### Dial time picker (horizontal)

> [image: Diagram of horizontal dial time picker measurements.]
> Horizontal dial time picker padding and size measurements

#### Baseline

##### Tokens & specs

Select a token set to view in the table's menu. Baseline time picker token sets are organized into dial and input sets. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens)

> [data module: TOKEN_TABLE designSystems/20543ce18892f7d9/components/39f4b152dd9bd292 - token table not captured]

#### Configurations

Vertical and horizontal orientation for dial time picker is the same for expressive and baseline.

###### 24-hour dial time picker

> [image: 2 24-hour baseline time picker dials with vertical and horizontal layouts.]
> 1. 24h dial in vertical layout (default on mobile)
> 2. 24h dial in horizontal layout

###### 12-hour and 24-hour input time pickers

> [image: Compare 12-hour and 24-hour baseline time picker inputs.]
> 1. 12h input
> 2. 24h input

##### Anatomy

###### Input time picker

> [image: Diagram identifying the 10 elements of a baseline input time picker.]
> 1. Headline
> 2. Time input field separator
> 3. Container
> 4. Period selector container
> 5. Period selector label text
> 6. Text buttons
> 7. Icon button
> 8. Time input field supporting text
> 9. Time input field label text
> 10. Time input field container

###### Dial time picker

> [image: Diagram identifying the 14 elements of a baseline dial time picker.]
> 1. Headline
> 2. Time selector separator
> 3. Container
> 4. Period selector container
> 5. Period selector label text
> 6. Clock dial selector center
> 7. Clock dial selector track
> 8. Text buttons
> 9. Icon button
> 10. Clock dial selector container
> 11. Clock dial label text
> 12. Clock dial container
> 13. Time selector label text
> 14. Time selector container

##### Color

Color values are implemented through design tokens. For design, this means working with color values that correspond with tokens. For implementation, a color value will be a token that references a value. Learn more about design tokens (https://m3.material.io/m3/pages/design-tokens/overview)

###### Input time picker color

> [image: Side-by-side light and dark diagrams indicating the 13 different color elements of a time picker input.]
> Input time picker color roles used for light and dark themes:
> 
> 1. On surface variant
> 2. On surface
> 3. Surface container highest
> 4. On surface
> 5. Tertiary container
> 6. On tertiary container
> 7. Surface container high
> 8. Outline
> 9. On surface
> 10. Primary
> 11. On surface variant
> 12. On primary container
> 13. Primary container

###### Dial time picker color

> [image: Side-by-side light and dark diagrams identifying the 17 different color elements of a baseline dial time picker.]
> Dial time picker color roles used for light and dark themes:
> 
> 1. On surface variant
> 2. On surface
> 3. Surface container highest
> 4. On surface
> 5. Tertiary container
> 6. On tertiary container
> 7. Surface container high
> 8. Outline
> 9. On surface
> 10. Primary
> 11. On primary
> 12. Primary
> 13. On surface variant
> 14. On surface
> 15. Surface container highest
> 16. On primary container
> 17. Primary container

##### States

> [image: Digram showing the 4 interactive states of a time picker, in both light theme and dark theme.]
> 1. Enabled
> 2. Hover
> 3. Focus
> 4. Pressed

States specs can be found in the token module above (https://m3.material.io/m3/pages/time-pickers/specs#2ccd9809-9246-4667-85fa-7747f4ac7349)

##### Measurements

###### Input time picker

> [image: Diagram of time picker input measurements.]
> Time picker input padding and size measurements

| Element | Attribute | Value |
|---|---|---|
| Container | Width | Dynamic |
| Height | Dynamic |  |
| Headline alignment | Left |  |
| Top/bottom padding | 24dp |  |
| Left/right padding | 24dp |  |
| Time input field container | Width | 96dp |
| Height | 72dp |  |
| Period selector container | Width | 52dp |
| Height | 72dp |  |

###### Dial time picker (vertical)

> [image: Diagram of baseline vertical dial time picker measurements.]
> Vertical dial time picker padding and size measurements

| Element | Attribute | Value |
|---|---|---|
| Container | Width | Dynamic |
| Height | Dynamic |  |
| Headline alignment | Left |  |
| Top/bottom padding | 24dp |  |
| Left/right padding | 24dp |  |
| Time selector container | Width | 96dp |
| Width (24h vertical) | 114dp |  |
| Height | 80dp |  |
| Period selector container | Width (vertical layout) | 52dp |
| Height (vertical layout) | 80dp |  |
| Width (horizontal layout) | 216dp |  |
| Height (horizontal layout) | 38dp |  |
| Clock dial container | Size | 256dp |
| Clock dial selector handle | Size | 48dp |
| Clock dial selector center | Size | 8dp |
| Clock dial selector track | Width | 2dp |

###### Dial time picker (horizontal)

> [image: Diagram of baseline horizontal dial time picker measurements.]
> Horizontal dial time picker padding and size measurements

| Element | Attribute | Value |
|---|---|---|
| Container | Width | Dynamic |
| Height | Dynamic |  |
| Headline alignment | Left |  |
| Top/bottom padding | 24dp |  |
| Left/right padding | 24dp |  |
| Time selector container | Width | 96dp |
| Width (24h vertical) | 114dp |  |
| Height | 80dp |  |
| Period selector container | Width (vertical layout) | 52dp |
| Height (vertical layout) | 80dp |  |
| Width (horizontal layout) | 216dp |  |
| Height (horizontal layout) | 38dp |  |
| Clock dial container | Size | 256dp |
| Clock dial selector handle | Size | 48dp |
| Clock dial selector center | Size | 8dp |
| Clock dial selector track | Width | 2dp |

## Guidelines

> [image: Full-scale presentation of three time picker variants: scroll, input, and dial.]
> Use the time picker that best complements the available space and existing interaction patterns:
> 
> 1. Scroll time picker
> 2. Input time picker
> 3. Dial input picker

#### Usage

Time pickers are used to enter a specific time value, usually hours and minutes. They can be placed inline with other content, on surfaces like bottom sheets, side sheets, menus, or in modal dialogs. Whenever possible, place time pickers inline so surrounding content remains visible.

Time pickers can be used for a wide range of use cases, like:

- Setting an alarm
- Scheduling a meeting
- Choosing a time range

There are three time pickers: **scroll**, **input**, and **dial**.

> [image: Scroll time picker setting an alert with an option for recurring alert and additional fields for day of week and AM or PM.]
> A scroll time picker can be used inline to set an alert

##### Scroll time picker

The scroll time picker is a compact way to select time. It’s best placed inline with other content, but can also be used on surfaces like a sheet, menu, or modal dialog.

Use **scroll** time pickers instead of **dial** pickers when you want people to see surrounding content.

**Scroll** time pickers can toggle to **input** time pickers.

> [image: Scroll time picker for a 12-hour clock, with AM/PM selector visible.]
> A scroll time picker for a 12-hour clock, with AM/PM selector visible

##### Input time picker

The input time picker uses keyboard entry to input time. Similar to scroll time picker, it can be used inline or modal, on any kind of surface.

Both the **dial** and **scroll** time pickers are built to toggle to **input** time pickers to ensure accessible time entry.

> [image: Input time picker for a 12-hour clock with the hour field active and highlighted and AM/PM selector visible.]
> Input selector for a 12-hour clock, with AM/PM selector

##### Dial time picker

Dial time pickers are the most engaging way to select time, but they take up the most space, and are only available in modal dialogs, not inline.

Avoid using dial time pickers for granular time selection, such as milliseconds for a stopwatch application.

**Dial** time pickers can toggle to **input** time pickers.

> [image: Dial time picker for a 12-hour clock with hour 7 selected.]
> When using a 12-hour clock for dial select, numbers only appear in the outer ring

##### Toggling to input selector

The input selector can be toggled from either the dial or scroll selector using the keyboard icon button.

Toggle back to dial picker with a clock icon. Toggle back to scroll picker with a swipe icon.

> [video: Dial time picker with keyboard icon button for toggling to input.]
> Selecting the keyboard icon switches to direct input. Selecting the dial icon switches back to dial input.

##### 24-hour time selection

The time picker should auto-adjust to 24-hour time settings, removing the AM and PM buttons, and adding the inner dial. For dial picker, time moves from 0-11 on the outer dial, switches to 12-23 on the inner dial, and returns to 00 on the outer dial for the 24th hour.

> [image: Time picker with scroll input, with the hour field set to 18 and the minute field set to 30.]
> 24-hour scroll and input time pickers have no AM and PM buttons

> [image: Time picker with dial input selecting hour 20. Hours 0–11 use an outer dial, while hours 13–24 use an inner dial.]
> 24-hour dial time picker has no AM and PM buttons, and has an inner dial

##### Alternate time selection components

Only use time pickers when any time can be chosen, down to the minute. If people only need to choose from preset times or intervals, consider using a simpler, smaller component like a button group, menu, or combo box.

> [image: Button groups listing multiple reservation times, with some missing.]
> **Do:** Use button groups when certain time options are unavailable

> [image: A calendar app showing multiple times for a meeting, in 15-minute increments.]
> **Do:** Use menus or combo boxes when time options are limited and part of a range

#### Customization

##### Text & containers

Typography can be customized for more expressive time selection experiences, such as stretching, narrowing, and rounding the text.

When using narrower and larger typography, use taller scroll field heights so the surrounding options are at least half-visible.

> [image: Scroll time picker with large, bold, and narrow numerals.]
> Adjust scroll field container height when increasing size of typography

##### Color

When customizing color, make sure both active and inactive values maintain the required contrast ratio with the scroll field background.

> [image: Scroll time picker with custom colors applied.]
> When customizing color, maintain proper contrast between the numerals and scroll field

##### Container (modal)

When in a modal dialog, the time picker container should always be visible, appearing above other screen elements in front of a scrim.

The container usually isn’t needed when inline with other content.

> [image: 2 input time pickers, with and without containers.]
> 1. Input time picker modal (with a container)
> 2. Input time picker inline (without a container)

##### Input toggle button

An icon button must be present to toggle from a dial or scroll time picker to an input time picker.

If not using the built-in toggle, make sure a toggle is placed nearby.

> [image: Cropped portion of dial selector without keyboard icon, removing path to input selector.]
> **Don't:** Don’t remove the built-in toggle button from dial or scroll time pickers without providing another way to toggle

#### Placement

##### Inline

Whenever possible, place time pickers inline with content, rather than as a modal dialog. This makes it much easier for people to reference other content on the page when making their decision.

> [video: A UI displaying a scroll time picker for the specific time of an event, surrounded by fields for date and setting time zone.]
> Inline time pickers can be shown and hidden to preserve space when not in use

##### Menus

On touch devices, when time pickers can't be placed inline, consider using a scroll time picker in a menu.

> [video: Scroll time picker displayed in a menu.]
> If inline layout is not possible, use a menu to fully display the time picker

##### Modals

Time pickers can be in modal dialogs above a scrim. However, modals should be used rarely, when the UI is too cluttered for more components.

Dial time pickers are only available in modals.

> [image: A modal showing input time picker above a UI filled with fields for event details.]
> Modals block all other actions when active, though can save space in a busy UI

#### Adaptive design

Scroll and input time pickers can resize to fit the container they’re placed in. Each field should resize evenly.

> [video: A calendar app using inline scroll time picker that expands when moving from compact to larger breakpoints.]
> Scroll fields should expand in larger panes to allow for larger tap targets

Dial time pickers should swap orientation or variant depending on the breakpoint and available vertical space. Avoid adding scrolling to dial time pickers.

For example:

- At larger breakpoints with more space, swap from the vertical to horizontal dial time picker
- When vertical space is reduced, like rotating a phone, swap to the landscape dial picker to avoid scrolling or cutting off the dial
- When vertical space is very limited, or the interface is zoomed in, swap from dial to a scroll or input time picker

> [image: A dial time picker in vertical configuration, which is too tall for mobile in landscape mode.]
> **Don't:** Don’t cut off the dial time picker. Instead, swap to horizontal orientation, or to another time picker.

#### Behavior

##### Scroll time pickers

Swipe the scroll fields to select a time value. Values snap into place when released.

Tap the inactive value above or below to navigate to it.

The keyboard icon swaps the component to an input time picker.

> [video: Scroll time picker with options to swipe and tap, or select the keyboard icon for direct input.]
> The scroll time picker supports both scrolling and direct input

##### Dial time pickers

When the dial time picker is opened, the hour field is selected by default. Once hour is selected by dial, the minutes field will activate to then select minutes by dial.

Selecting either field will reactivate the corresponding dial to select another option.

The keyboard icon swaps the component to an input time picker.

> [video: Dial time picker with hour field selected, and keyboard icon to access direct input.]
> The dial time picker supports both direct and dial input

##### Input time picker

Select a text field to activate the keyboard entry and input a time value.

Errors should appear below the time picker, and highlight the invalid field with an error color scheme.

> [image: Input time picker with swiping icon to access scroll selector.]
> The swipe icon allows the input selector to switch to scroll selector

##### Modals & motion

When appearing in a modal, time pickers use appearing and disappearing transitions (https://m3.material.io/m3/pages/dialogs/guidelines#71058dbd-d228-4cd5-95e6-eb39761f4c29) similar to dialogs.

The **OK** button confirms the selection and closes the modal. The **Cancel** button, and interacting on the scrim, dismisses the changes and closes the modal.

> [video: Time picker enter and exit transitions based on dialogs.]
> **OK** or **Cancel** closes the modal

## Accessibility

#### Use cases

People should be able to use assistive technology to:

- Select or enter hours, minutes, seconds, or milliseconds
- Choose between 12-hour or 24-hour clock format
- Enter time selection directly using input fields

#### Interaction & style

Material requires time pickers to allow direct time entry through text input in addition to the scroll and dial selector. This toggle is built into the component by default.

Allowing text input makes it easier for those using keyboard inputs rather than touch screens.

> [image: Time picker with active manual text input for hours.]
> Text input is available for both dial and scroll time pickers

##### Targets

Targets for a scroll field’s inactive values need to be at least 48dp high.

The tap targets for the AM/PM button and input toggle need to be at least 48x48dp.

> [image: Diagram showing scroll fields' target sizes.]
> Scroll fields, whether active or inactive, must be at least 48dp high

Targets for each dial item need to be at least 48x48dp.

> [image: Dial time picker selector specs, selecting hour 7.]
> Dial targets should be a minimum of 48x48dp

#### Keyboard navigation

| **Keys** | **Actions** |
|---|---|
| **Tab** | Focus lands on (non-disabled) time slot, and moves to the next element |
| **Shift** + **Tab** | Focus moves to the previous element |
| **Arrow keys** | Focus moves between hours or minutes, once hour or minute field is selected. When AM/PM radio group is focused, selection moves between AM and PM. Up / down moves to previous / next option in scroll field. |
| **Space** or **Enter** | Activates the (non-disabled) time slot or button. Allows direct entry of numbers in input. Confirms hour and minute for dial, input, and scroll. |

#### Labeling elements

The hour and minute fields have different roles depending on the type of time picker.

> [image: Accessibility tag on a dial time picker's hour field lists “Toggle” for the element.]
> On dial time pickers, the fields are toggles, not directly editable text fields

> [image: Accessibility tag on an input time picker's hour field lists “Text input” for role.]
> On input time pickers, the fields are text inputs

> [image: Accessibility tag on a scroll time picker's hour  field lists “Rotor” for element.]
> On scroll time pickers, the fields are rotors

The AM/PM buttons use a **radio group** role, as only one can be selected at a time.

> [image: Accessibility tag on the AM button lists “Label: AM, Role: Button.”]
> The AM/PM buttons are **radio group**. Selecting one unselects the other.

Each hour on the dial input is listed out of 12 for a 12-hour dial. Minutes are listed out of 60. Examples:

- “Hour 7 of 12”
- “Hour 23”
- “Minute 24 of 60”

> [image: Accessibility tag on the time picker's dial selector lists "Hour 7 of 12.”]
> The label on a dial time picker shows the hour out of 12, on a 12-hour dial

| **Element** | **Accessibility label** | **Role (Wiz and Jetpack Compose)** | **Role (Android Views)** |
|---|---|---|---|
| Hour input | Hour | Text input | Text input |
| Hour scroll | Hour | Rotor (element) | Rotor (element) |
| Hour dial | Hour | Toggle (element) | Toggle (element) |
| Minute input | Minute | Text input | Text input |
| Minute dial | Minute | Rotor (element) | Rotor (element) |
| Minute toggle | Minute | Toggle (element) | Toggle (element) |
| AM/PM selection | AM PM | Radio group | Radio group |
| Picker toggle button | Toggle input picker Toggle dial picker Toggle scroll picker | Button | Button |
| Cancel button | Cancel | Button | Button |
| OK button | OK | Button | Button |
| Clock dial time selection | 12-hour: Hour {Value} of 12 24-hour: Hour {Value} Minutes: Minute {Value} of 60 | Button | Button |

#### Navigation

##### Initial focus

Initial focus lands on the hour field.

> [image: Dial time picker with hour in focus.]
> The hour field is focused first

##### Dial navigation

**Tab** to move through the hour, minute, and AM/PM options. Use arrow keys to toggle between AM and PM, and **Enter** to select.

**Enter** on the hour or minute field will allow selection of specific numbers. Once focus moves to the dial, it begins on minute 0 or hour 12. **Right** or **Down** will move through hours or minutes clockwise. **Left** or **Up** will move counter-clockwise.

Selecting **Enter** will confirm hour or minute.

> [video: A dial time picker with Tab and Left key moving the dial selector clockwise.]
> **Right** or **Down** moves the dial clockwise. **Left** or **Up** moves the dial counter-clockwise.

## Tokens (non-colour values)

Extracted from the site's token data module (https://m3.material.io/_dsm/data/dsdb-m3/2026-12-08_15-50-10/TOKEN_TABLE.39f4b152dd9bd292.json); colour tokens omitted; where a token has several context values (e.g. sizes XS..XL) up to three are shown.

### Time pickers (`md.comp.time-pickers`)

| Token | Value | References |
|---|---|---|
| `md.comp.time-pickers.dial.face.container.size` | 256dp |  |
| `md.comp.time-pickers.dial.gap.vertical` | 12dp | `md.sys.measurement.space150` |
| `md.comp.time-pickers.dial.horizontal.gap.fields-periods` | 16dp | `md.sys.measurement.space200` |
| `md.comp.time-pickers.dial.horizontal.gap.horizontal` | 52dp |  |
| `md.comp.time-pickers.dial.horizontal.gap.vertical` | 24dp | `md.sys.measurement.space300` |
| `md.comp.time-pickers.dial.horizontal.padding.horizontal` | 24dp | `md.sys.measurement.space300` |
| `md.comp.time-pickers.dial.horizontal.padding.vertical` | 24dp | `md.sys.measurement.space300` |
| `md.comp.time-pickers.dial.horizontal.period-selector.gap` | 16dp | `md.sys.measurement.space200` |
| `md.comp.time-pickers.dial.horizontal.period-selector.selected.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.time-pickers.dial.horizontal.period-selector.width` | 100dp |  |
| `md.comp.time-pickers.dial.hour.label-text.type` | type 16sp/24sp w500 / type 16sp/24sp w400 | `md.sys.typescale.body-large` |
| `md.comp.time-pickers.dial.selector.center.container.size` | 8dp |  |
| `md.comp.time-pickers.dial.selector.handle.container.size` | 48dp |  |
| `md.comp.time-pickers.dial.selector.track.width` | 2dp |  |
| `md.comp.time-pickers.dial.vertical.scroll-field.container.width` | 132dp |  |
| `md.comp.time-pickers.focused.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.time-pickers.focused.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.time-pickers.focused.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.time-pickers.gap.actions` | 8dp | `md.sys.measurement.space100` |
| `md.comp.time-pickers.gap.fields-periods` | 8dp | `md.sys.measurement.space100` |
| `md.comp.time-pickers.hovered.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.time-pickers.inline.gap.periods-input-toggle` | 8dp | `md.sys.measurement.space100` |
| `md.comp.time-pickers.inline.period-selector.selected.shape` | corner 12dp | `md.sys.shape.corner.medium` |
| `md.comp.time-pickers.inline.period-selector.width` | 40dp |  |
| `md.comp.time-pickers.inline.scroll-field.items.gap` | 24dp | `md.sys.measurement.space300` |
| `md.comp.time-pickers.modal.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.time-pickers.modal.period-selector.selected.shape` | corner 16dp | `md.sys.shape.corner.large` |
| `md.comp.time-pickers.modal.period-selector.unselected.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.time-pickers.modal.period-selector.width` | 56dp |  |
| `md.comp.time-pickers.padding.horizontal` | 12dp | `md.sys.measurement.space150` |
| `md.comp.time-pickers.padding.vertical` | 12dp | `md.sys.measurement.space150` |
| `md.comp.time-pickers.period-selector.gap` | 8dp | `md.sys.measurement.space100` |
| `md.comp.time-pickers.period-selector.selected.label-text.type` | type 16sp/24sp w700 | `md.sys.typescale.emphasized.title-medium` |
| `md.comp.time-pickers.period-selector.unselected.label-text.type` | type 16sp/24sp w700 / type 16sp/24sp w500 | `md.sys.typescale.title-medium` |
| `md.comp.time-pickers.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.time-pickers.scroll-field.container.height` | 120dp |  |
| `md.comp.time-pickers.scroll-field.container.width` | 100dp |  |
| `md.comp.time-pickers.separator.label-text.type` | type 57sp/64sp w700 / type 57sp/64sp w500 | `md.sys.typescale.emphasized.display-large` |
| `md.comp.time-pickers.separator.width` | 16dp |  |

### Time picker - Input (`md.comp.time-input`)

| Token | Value | References |
|---|---|---|
| `md.comp.time-input.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.time-input.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.time-input.focus.indicator.outline.offset` | 2dp | `md.sys.state.focus-indicator.outer-offset` |
| `md.comp.time-input.focus.indicator.thickness` | 3dp | `md.sys.state.focus-indicator.thickness` |
| `md.comp.time-input.headline.line-height` | line height 16sp | `md.sys.typescale.label-medium.line-height` |
| `md.comp.time-input.headline.size` | size 12sp | `md.sys.typescale.label-medium.size` |
| `md.comp.time-input.headline.type` | type 12sp/16sp w700 / type 12sp/16sp w500 | `md.comp.time-input.headline.font` |
| `md.comp.time-input.headline.weight` | weight 700 / weight 500 | `md.sys.typescale.label-medium.weight` |
| `md.comp.time-input.period-selector.container.height` | 72dp |  |
| `md.comp.time-input.period-selector.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.time-input.period-selector.container.width` | 52dp |  |
| `md.comp.time-input.period-selector.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.time-input.period-selector.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.time-input.period-selector.label-text.line-height` | line height 24sp | `md.sys.typescale.title-medium.line-height` |
| `md.comp.time-input.period-selector.label-text.size` | size 16sp | `md.sys.typescale.title-medium.size` |
| `md.comp.time-input.period-selector.label-text.type` | type 16sp/24sp w700 / type 16sp/24sp w500 | `md.comp.time-input.period-selector.label-text.font` |
| `md.comp.time-input.period-selector.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.title-medium.weight` |
| `md.comp.time-input.period-selector.outline.width` | 1dp |  |
| `md.comp.time-input.period-selector.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.time-input.time-input-field.container.height` | 72dp |  |
| `md.comp.time-input.time-input-field.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.time-input.time-input-field.container.width` | 96dp |  |
| `md.comp.time-input.time-input-field.focus.outline.width` | 2dp |  |
| `md.comp.time-input.time-input-field.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.time-input.time-input-field.label-text.line-height` | line height 52sp | `md.sys.typescale.display-medium.line-height` |
| `md.comp.time-input.time-input-field.label-text.size` | size 45sp | `md.sys.typescale.display-medium.size` |
| `md.comp.time-input.time-input-field.label-text.type` | type 45sp/52sp w500 / type 45sp/52sp w400 / type 45sp/52sp w700 | `md.comp.time-input.time-input-field.label-text.font` |
| `md.comp.time-input.time-input-field.label-text.weight` | weight 700 / weight 500 / weight 400 | `md.sys.typescale.display-medium.weight` |
| `md.comp.time-input.time-input-field.separator.line-height` | line height 64sp | `md.sys.typescale.display-large.line-height` |
| `md.comp.time-input.time-input-field.separator.size` | size 57sp | `md.sys.typescale.display-large.size` |
| `md.comp.time-input.time-input-field.separator.type` | type 57sp/64sp w500 / type 57sp/64sp w400 / type 57sp/64sp w700 | `md.comp.time-input.time-input-field.separator.font` |
| `md.comp.time-input.time-input-field.separator.weight` | weight 700 / weight 500 / weight 400 | `md.sys.typescale.display-large.weight` |
| `md.comp.time-input.time-input-field.supporting-text.line-height` | line height 16sp | `md.sys.typescale.body-small.line-height` |
| `md.comp.time-input.time-input-field.supporting-text.size` | size 12sp | `md.sys.typescale.body-small.size` |
| `md.comp.time-input.time-input-field.supporting-text.type` | type 12sp/16sp w500 / type 12sp/16sp w400 | `md.comp.time-input.time-input-field.supporting-text.font` |
| `md.comp.time-input.time-input-field.supporting-text.weight` | weight 500 / weight 400 | `md.sys.typescale.body-small.weight` |

### Time picker - Dial (`md.comp.time-picker`)

| Token | Value | References |
|---|---|---|
| `md.comp.time-picker.clock-dial.container.size` | 256dp |  |
| `md.comp.time-picker.clock-dial.label-text.line-height` | line height 24sp | `md.sys.typescale.body-large.line-height` |
| `md.comp.time-picker.clock-dial.label-text.size` | size 16sp | `md.sys.typescale.body-large.size` |
| `md.comp.time-picker.clock-dial.label-text.type` | type 16sp/24sp w500 / type 16sp/24sp w400 | `md.comp.time-picker.clock-dial.label-text.font` |
| `md.comp.time-picker.clock-dial.label-text.weight` | weight 500 / weight 400 | `md.sys.typescale.body-large.weight` |
| `md.comp.time-picker.clock-dial.selector.center.container.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.time-picker.clock-dial.selector.center.container.size` | 8dp |  |
| `md.comp.time-picker.clock-dial.selector.handle.container.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.time-picker.clock-dial.selector.handle.container.size` | 48dp |  |
| `md.comp.time-picker.clock-dial.selector.track.container.width` | 2dp |  |
| `md.comp.time-picker.clock-dial.shape` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.time-picker.clock-dial.shape.ignore` | SHAPE_FAMILY_CIRCULAR | `md.sys.shape.corner.full` |
| `md.comp.time-picker.container.elevation` | elevation 6dp | `md.sys.elevation.level3` |
| `md.comp.time-picker.container.shape` | corner 28dp | `md.sys.shape.corner.extra-large` |
| `md.comp.time-picker.headline.line-height` | line height 16sp | `md.sys.typescale.label-medium.line-height` |
| `md.comp.time-picker.headline.size` | size 12sp | `md.sys.typescale.label-medium.size` |
| `md.comp.time-picker.headline.type` | type 12sp/16sp w700 / type 12sp/16sp w500 | `md.comp.time-picker.headline.font` |
| `md.comp.time-picker.headline.weight` | weight 700 / weight 500 | `md.sys.typescale.label-medium.weight` |
| `md.comp.time-picker.period-selector.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.time-picker.period-selector.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.time-picker.period-selector.horizontal.container.height` | 38dp |  |
| `md.comp.time-picker.period-selector.horizontal.container.width` | 216dp |  |
| `md.comp.time-picker.period-selector.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.time-picker.period-selector.label-text.line-height` | line height 24sp | `md.sys.typescale.title-medium.line-height` |
| `md.comp.time-picker.period-selector.label-text.size` | size 16sp | `md.sys.typescale.title-medium.size` |
| `md.comp.time-picker.period-selector.label-text.type` | type 16sp/24sp w700 / type 16sp/24sp w500 | `md.comp.time-picker.period-selector.label-text.font` |
| `md.comp.time-picker.period-selector.label-text.weight` | weight 700 / weight 500 | `md.sys.typescale.title-medium.weight` |
| `md.comp.time-picker.period-selector.outline.width` | 1dp |  |
| `md.comp.time-picker.period-selector.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.time-picker.period-selector.vertical.container.height` | 80dp |  |
| `md.comp.time-picker.period-selector.vertical.container.width` | 52dp |  |
| `md.comp.time-picker.time-selector.24h-vertical.container.width` | 114dp |  |
| `md.comp.time-picker.time-selector.container.height` | 80dp |  |
| `md.comp.time-picker.time-selector.container.shape` | corner 8dp | `md.sys.shape.corner.small` |
| `md.comp.time-picker.time-selector.container.width` | 96dp |  |
| `md.comp.time-picker.time-selector.focus.state-layer.opacity` | opacity 0.1 | `md.sys.state.focus.state-layer-opacity` |
| `md.comp.time-picker.time-selector.hover.state-layer.opacity` | opacity 0.08 | `md.sys.state.hover.state-layer-opacity` |
| `md.comp.time-picker.time-selector.label-text.line-height` | line height 64sp | `md.sys.typescale.display-large.line-height` |
| `md.comp.time-picker.time-selector.label-text.size` | size 57sp | `md.sys.typescale.display-large.size` |
| `md.comp.time-picker.time-selector.label-text.type` | type 57sp/64sp w500 / type 57sp/64sp w400 / type 57sp/64sp w700 | `md.comp.time-picker.time-selector.label-text.font` |
| `md.comp.time-picker.time-selector.label-text.weight` | weight 700 / weight 500 / weight 400 | `md.sys.typescale.display-large.weight` |
| `md.comp.time-picker.time-selector.pressed.state-layer.opacity` | opacity 0.1 | `md.sys.state.pressed.state-layer-opacity` |
| `md.comp.time-picker.time-selector.separator.line-height` | line height 64sp | `md.sys.typescale.display-large.line-height` |
| `md.comp.time-picker.time-selector.separator.size` | size 57sp | `md.sys.typescale.display-large.size` |
| `md.comp.time-picker.time-selector.separator.type` | type 57sp/64sp w500 / type 57sp/64sp w400 / type 57sp/64sp w700 | `md.comp.time-picker.time-selector.separator.font` |
| `md.comp.time-picker.time-selector.separator.weight` | weight 700 / weight 500 / weight 400 | `md.sys.typescale.display-large.weight` |

