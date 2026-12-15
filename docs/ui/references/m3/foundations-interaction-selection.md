# Selection

- Source: https://m3.material.io/foundations/interaction/selection
- Retrieved: 2026-12-15
- Content JSON: https://m3.material.io/_dsm/content/m3/2026-12-08_15-50-10/0dfa5930-0695-4d99-a58a-2a7705c79d66.json
- Page updated (per site data): 2026-11-30T22:16:55.879Z
- Note: automated text extraction from the Material Design 3 site content data; images are replaced by their alt text / captions. (c) Google, Material Design; kept as a local reference copy.

Selection is how people interact with UI elements or choose which items to act on

## Tab 1

- Selection is shown through changes to surface color or other visible elements
- An entire component can be selected, or just certain parts in a component
- Selection can be performed via tap, cursor, keyboard, or voice

#### Resources

| Type | Link | Status |
|---|---|---|
| Design | Design Kit (Figma) (https://goo.gle/m3-design-kit) | Available |

#### Selection indicators

Selections are displayed using a check mark icon, a checkbox component, a change in surface color, or a combination.

Selections are inherited by the following components: 

- Cards
- Checkboxes
- Chips
- Data tables
- Icon buttons
- List items
- Menu items
- Pickers
- Radio buttons
- Segmented buttons
- Sliders
- Switch

> [image: Seven types of selected  components.]
> Selected components:
> 
> 1. Segmented buttons
> 2. Chips
> 3. List items 
> 4. Checkboxes
> 5. Radio buttons 
> 6. Switch
> 7. Slider

The following components use an active indicator to represent which item is currently selected:

- Navigation bar
- Navigation drawer
- Navigation rail
- Tabs

The color and shape of the active indicator varies between components. In these components, only one item should be selected at a time.

> [image: Tabs and navigation drawer with one destination item selected. Selection is identified with an active indicator.]
> Selected components with active indicators:
> 
> 1. Tab
> 2. Expanded navigation rail

#### Types of selection

##### Touch

On touch devices, select items using:

- Long press touch or two-finger touch
- Selection shortcut, if available, such as tapping an avatar

> [video: Touch used to select 3 list items one after another.]
> Items in a list selected via touch

##### Entering & exiting selection mode

To select an item and enter selection mode, long press the item or use a shortcut, such as tapping the item’s avatar. To select additional items, tap each of them.

To exit a selection mode, tap each selected item until they’re unselected, or tap an action on the toolbar.

> [video: List items are tapped to select and unselect them.]
> Entering and exiting selection mode

##### Larger selections

To select multiple items simultaneously, long press and drag across items. Don’t use this gesture combination if it's already in use to pick up and move items, like cards.

> [video: Long press and drag used to select multiple images in a photo feed.]
> **Do:** **Long press** and **drag** can be used together to select items in batches

> [video: Long press and drag combination used to move cards, but can’t be used to batch select items while in use.]
> **Don't:** If the **long press** and **drag** combination is already in use to pick up and move components, like cards, then the combined gesture can’t also be used for selecting items in batches

##### Click

On desktop, checkboxes are always visible when selection is the primary activity. When selection is secondary, checkboxes (or other indicators) are displayed:

- As a single checkbox for that item on hover
- For all items after one item is selected

To make a selection, hover over an item to reveal a checkbox. The checkbox can then be clicked.

> [video: Checkboxes being selected and unselected.]
> Checkboxes are visible by default in this table because selection is a primary activity
