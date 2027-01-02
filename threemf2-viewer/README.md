# threemf2-viewer

An interactive 3D viewer for 3MF files that runs in the browser, on the GPU.

It shows the same as [`threemf2-thumbnail`](../threemf2-thumbnail) and finds shapes the same way. Only plain
meshes are drawn as triangles. For everything else, the GPU finds the surface along the ray of every pixel, so
nothing is turned into a mesh first and curves stay round at every zoom:

- **Beam lattices**: the exact shape of every beam, cap and ball, also when clipped by a mesh
- **Boolean shapes**: all operations, nested up to 16 levels, also with beam lattices
- **Implicit surfaces**: a function in WGSL, evaluated by stepping along the ray
- **Displacement meshes**: the real shape of the surface, found in the image by rays, without making more triangles

Colors, textures and split model files work as in thumbnails.

## Run it

This needs the WebAssembly target and `wasm-bindgen`, in the version that `Cargo.lock` has:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131
cargo run --release -p threemf2-viewer --example serve
```

Then open <http://localhost:8080>. With a folder as an argument (`-- path/to/models`), its files can be opened with
a link such as `http://localhost:8080/?file=files/model.3mf`.

The browser needs WebGPU, and only offers it to pages from `localhost` or over HTTPS. Without it, the page tells what is
missing.

**Open a demo file** in the toolbar offers some of the test files of this repository. [`web/demos.json`](web/demos.json)
lists them. To add one, enter its path in the repository. It cannot be on Git LFS, as those files are not published.

The page is only files, without a server of its own. The workflow
[`viewer-pages.yml`](../.github/workflows/viewer-pages.yml) builds it and publishes it to GitHub Pages when the viewer
changes on `main`, or when it is started by hand. For this, choose "GitHub Actions" as the source under Settings > Pages
of the repository.

| Control | Mouse | Touch | Keyboard |
|---|---|---|---|
| Turn around a point of the model | Drag from there with the middle button, or with Alt | One finger | Arrow keys |
| Move | Drag with the right button, or with Shift | Two fingers | |
| Zoom | Wheel | Two fingers | `+` and `-` |
| Select | Click, or Ctrl and click for several | Tap. "Select several" in the toolbar lets each tap add to it | `Esc` for nothing |
| Select the part of a boolean shape, or what is inside of an item | Click it again | Tap it again | |
| Select with a frame | Drag, or with Ctrl to add to the selection | One finger, after "Select with a frame" in the toolbar | |
| Menu for the selection | Right click | Hold a finger on it, or "⋯" next to its name | Menu key |
| Look at the selection, or everything | Double click in the tree, or the menu | The menu | `f` |
| Select everything | | | `Ctrl+A` |
| Hide the selection, or show everything | The menu | The menu | `h`, `Shift+H` |
| Look from the front, back, left, right, top or bottom, or as at the start | The cube | The cube | `1` to `6`, `0` |
| Turn the ruler on or off | "Ruler" in the toolbar | "Ruler" in the toolbar | `r` |
| Indicate the view orientation | "Indicate view orientation" in the toolbar | The same | `v` |

The point where a drag starts stays where it is while the view turns, and a small ring marks it. If there is nothing at
that point, or with the arrow keys and the cube, the view turns around its middle, at the depth of the last such point.

Press `?` or click the keyboard icon in the toolbar to see all controls. A short hint about them is shown until you close
it. Point at a button or option to see what it does and its key. The keys for the view also work right after a click in
the toolbar or the tree.

The toolbar has what changes the view: where to look from, what to display, the selection, see-through, the section and
the ruler. The gear opens the settings: the theme, axes, grid, scale, highlights and build platform. The browser
remembers whether they are open. The icon next to it shows the version of the viewer and which 3MF specifications it
supports.

The cube in the corner shows from where the camera looks. Click a side, edge or corner of it to look from there, or
drag it to turn the view. The zoom stays the same if you changed it. Otherwise, everything is fitted into the view.

**Axes** shows arrows at the origin of the file: X in red, Y in green and Z in blue, as on the cube. They have the same
size at every zoom, and are faint behind other things. **Grid** adds an endless grid on the XY plane through the origin.
Its cells are 1, 10, 100 and so on units wide, depending on the zoom. In JavaScript, use `setAxes(enable)`,
`setGrid(enable)` and `setGridUnit(size)`. In Rust, use `Settings::origin_axes` and `Settings::grid_color`, which are off by
default, and `Settings::grid_unit`.

## Units

**Work in** in the settings chooses the unit for all lengths that the page shows or takes: micron, millimeter, centimeter,
inch, foot or meter, which are those of 3MF. It is the one of the file unless another one is chosen, and the browser
remembers it. The symbol below the view cube shows the current one, and a click on it opens the setting. Sizes, positions, layers, the ruler, the scale, the grid and the build platform follow it.

This only changes the page. The file keeps its unit, and entered positions are converted to it. Only new projects get the
chosen unit.

The `Viewer` and `Loader` use the unit of the file for everything but the platform. In JavaScript, `unit()` of the
`Loader` returns its name, and [`web/units.js`](web/units.js) converts lengths.

## Ruler

**Ruler** shows the distance between two points on the model, in total and along each axis. Click
both points; a third click starts again, and `Esc` removes them. A point next to a corner of a mesh is exactly on that
corner, and is marked in magenta. Other points are where the center of the pixel meets the surface, so zoom in to place
them more exactly. Points on see-through objects are on what is solid behind them.

In JavaScript, use `pickPoint(x, y)`, `project(positions)`; [`web/ruler.js`](web/ruler.js) draws the ruler.
In Rust, use `Renderer::pick_point` and `Camera::project`.

## View orientation

**Indicate view orientation** turns the view along a vector, which points from the model to the camera: `0, 0, 1` looks
at the top. Enter it, or click the model to pick it:

- **Face normal**: the normal of the triangle, or of the surface of a beam lattice or implicit surface. That of an implicit
  surface is the gradient of its value, which is its first derivative.
- **Triangle edge**: the direction of the nearest edge of the triangle. Only meshes, and boolean shapes of them, have edges.
  Of the two directions, it is the one toward the camera.

The Z axis always points up in the image, so a vector does not turn the image around the direction of the view.

In JavaScript, use `pickNormal(x, y)`, `pickEdge(x, y)`, `anglesToward(x, y, z)` and `turnAround(x, y, z)`. In Rust, use
`Renderer::pick_direction`, `Camera::angles_toward` and `Camera::turn_around`.

## Move and turn

**Move and turn** (`T`) shows handles at the selected object, as long as it is on. They change the same position and rotation
as the fields in the Nodes view:

- **Arrows** move along an axis, and **squares** along two.
- **Rings** turn around an axis. Objects that are flattened have none.

A see-through preview follows the pointer. The file and the view only change when the handle is let go, as a single step to
undo. Hold `Ctrl` for round steps, which depend on the zoom and the unit to work in, or 15° for rings. `Esc` cancels.

The handles are at the origin of the object, which the position stands for, and can be away from its surface. Their axes are
those of the build, or of the assembly or boolean shape around it. To move a part of these, choose it in the tree, or let
clicks select parts. If they are used several times, this changes all copies. Parts of boolean shapes have a box as preview.
A build with toolpaths has to stay as it is, and slices keep objects upright, see [below](#slices-and-toolpaths).

**Several objects** move together if they are items of the build, or parts of the same assembly or boolean shape. The handles
are in the middle of them then. They turn together around it, or each on its own, which leaves them where they are. This is
a single step to undo as well. If more than 12 turn on their own, they have boxes as preview. Parts that are selected
together with what they are in just move along.

In JavaScript, use `gizmo(width, height)`, `dragGizmo(…)` and `endDrag()` of the `Viewer`. In Rust, use `NodeDetails::place`,
`places_to_move`, `Gizmo` and `Renderer::set_previews`.

## Scale

The ruler along the bottom of the 3D view shows how long things on the screen are. It starts with 0 at the left, stays in
place when the model moves, and its steps change with the zoom. With perspective, close things look larger, so it is only
right at the depth of the point that the view turns around, and its numbers are marked with ≈. **Scale** turns it off.

In JavaScript, use `visibleHeight()`; [`web/scale-ruler.js`](web/scale-ruler.js) draws the ruler. In Rust, use
`Camera::visible_height`.

## Build platform

**Build platform** in the settings shows the space that a printer can fill: a cuboid, one with round upright edges, or a cylinder. Its floor is on
the XY plane through the origin of the file, which is at the front left corner or in the center of the floor. The browser
remembers the sizes in millimeters, so the platform stays as large for files in other units. Objects as stored are shown without
it, because they have no place on the platform.

In JavaScript, use `setPlatform(shape, width, depth, height, cornerRadius, isCentered)` in millimeters with `cuboid`, `rounded` or
`cylinder` (whose diameter is the width), `clearPlatform()` and `fitPlatform()`. In Rust, use `Settings::platform`, whose
sizes are in the unit of the file.

The page is light or dark like the system, unless another theme is chosen in the settings.

## Modes

- **Build** shows the final result: every item of the build at its place, with beam lattices clipped and boolean
  operations done.
- **Slices** and **Toolpaths** show the layers of files that have them, see below.
- **Objects** shows the data of one object as it is stored: in its own coordinates, with complete beam lattices,
  and boolean shapes as their uncut base and operands. The list has every object in the file, also those that are
  not in the build. Turn off the surface and turn on the wireframe to see parts inside of others.

In JavaScript, a `Loader` prepares these with `build()`, `objects()` and `object(index)`. In Rust, use
`Content::from_build`, or `list_objects` and `Content::from_object`.

Finding the open edges and sorting the triangles takes most of that time for large meshes. The `Loader` keeps both, so that
only changed meshes need it again. In Rust, use a `SceneCache` with `Content::from_build_with`.

## Problems

Files are shown as well as possible. If something in a file is ignored or shown differently than intended, a list in the
corner of the view tells what: missing or unreadable images, colors that do not exist, triangles without an area, and
extensions that are not supported. In JavaScript, use `problems()` of the `Loader` and of what it prepares. In Rust, use
`list_problems` and `Content::problems`.

If the graphics memory is full, the image gets fewer pixels, and the page says so.

## Supports

Objects of the types `support` and `solidsupport` are drawn in a single blue, whatever colors they have, together with
everything inside of them. "Supports in blue" turns this off, and is only there for files with supports. Those of the
type `support`, and `surface`, can be open walls. They are visible from both sides, and the section does not fill them.

In JavaScript, use `hasSupports()` and `setMarkSupports(enable)`. In Rust, use `Settings::support_color`, which is off by
default.

## Open edges

In a manifold mesh, every edge joins exactly two triangles. All other edges are drawn as thick yellow lines, which show
through whatever is in front of them, and the tree shows how many there are. Triangles with vertices of their own at exactly
the same place count as joined. Objects of the types `support` and `surface` can be open, so theirs are not shown, and
neither are those of the parts of finished boolean shapes.

In JavaScript, use `hasOpenEdges()` and `setOpenEdges(enable)`. In Rust, use `Settings::open_edge_color`, which is off by
default, and `TreeNode::open_edges`.

## Displacement

Surfaces that an image raises or lowers have their real shape, with the colors of the mesh. The graphics card finds it for every
pixel with a ray through the image, so the file keeps its few triangles. The gaps next to flat triangles are closed with walls,
as the specification asks for. The menu with the eye can put the image on the flat surface instead, as in thumbnails, or
leave it out. This choice is only there for files with displaced surfaces.

- Boolean shapes cut or join the real shape of their base. 3MF does not allow displaced operands.
- Filled sections use the flat surface with the image on it, for the whole scene. Open sections cut the real shape.
- The wireframe, the open edges and the corners for the ruler are those of the flat mesh, and so is the size in the details.
- Triangles stay flat if their displacement is incomplete, the image cannot be read, or a direction does not point outward.

In JavaScript, use `hasDisplacement()` and `setDisplacement(view)` with `shape`, `image` or `off`. In Rust, use
`Settings::displacement`, which is `Image` by default, and `SceneData::has_displacement`.

## Slices and toolpaths

A slider on the right goes through the layers, and `Page Up` and `Page Down` move it by one. All layers up to the chosen one are
shown, which stands out from the others, or only that one.

- **Slices** are drawn as solids with straight sides, at the place of their object in the build. They are filled
  where contours go around, except for holes in the other direction. Contours that are not closed only get sides.
  Objects without slices are left out, as are tilted ones, whose slices do not fit anymore. The slices of an assembly or
  boolean shape stand for everything in it, so those of its parts are not used.
- **Toolpaths** are drawn as lines, as wide as the bead or laser spot of their profile, but at least one pixel.
  Their colors stand for the profile, the laser or the kind of line. Jumps between lines are not shown.

Both only fit what they were made for, so some changes are refused until their link is removed in the Nodes view:

- **An object with slices** can be moved in all directions and turned around Z, but not tilted, also not by an assembly around it. The
  parts of an assembly or boolean shape with slices cannot be moved, added, removed or replaced.
- **A build with toolpaths** cannot be changed at all, except for names, part numbers and colors. New objects can still be added to
  the file, as long as they are not in the build.

There is no selection, section or see-through in these modes. In JavaScript, use `hasSlices()`, `slices()`,
`hasToolpaths()` and `toolpaths()` of the `Loader`, and `layerHeights()`, `layerNotes()`, `setLayers(first, last)`,
`setLineColors(colors)` and `legend()`. In Rust, use `LayerData`, `Renderer::set_layers` and `Settings::layers`.

## Tree and selection

The tree lists everything that is shown, with the components of assemblies and the parts of boolean shapes inside
of them. Selected objects get an outline, which is also visible through other objects. The boxes hide objects, and "Only show selection" hides all others.

What clicks and frames in the view select is chosen in the selection menu:

- **Item**: the whole item of the build
- **Object**: a single mesh, beam lattice or boolean shape
- **Part**: the base or operand of a boolean shape that the surface under the pointer comes from

A second click selects what is inside: the object of an item, then the part of a boolean shape. Clicks on other things in
the same item or shape then stay at that level, until you click something else.

A frame selects everything that is visible in it, and what is completely in it behind other things. **Only completely
in frame** in the selection menu leaves out what is also visible outside of it. Something that is covered by other things
has to be in the frame with its whole box along the axes, which can be larger than the object. While the ruler or another
tool needs clicks on the model, and in the Slices and Toolpaths modes, the left button turns the view instead.

A right click opens a menu to zoom to the selection, hide it or everything else, see through it, move it, or duplicate and
delete items. On empty space, it is for everything. This also works in the tree.

With several items selected, the menu also combines them: **Join** makes one shape of all, **Cut** removes what the others
cover from the one that was clicked, and **Keep only the overlap** keeps what all of them cover. A boolean shape replaces the
items in the build, and everything stays where it is. 3MF allows only one of them to be a boolean shape or to have a
displacement, which has to be the one that is cut. The others have to be meshes.

A panel in the corner shows the details of the selection, such as its size, number of triangles, part number and
metadata. The size is that along the axes, as the object is placed. For cut beam lattices and boolean shapes it is
the size of a box that contains them, which can be larger than the shape.

In JavaScript, use `tree()`, `pick(x, y, mode)`, `pickFrame(…)`, `select(nodes)`, `selectionDetails()`, `hide(nodes)`, `setOnlySelected(enable)` and
`fitSelection()`. In Rust, use `SceneData::tree`, `ObjectTree::bounds`, `ObjectTree::counts`, `Selection`, `Renderer::select`, `Renderer::pick`,
`Renderer::pick_area` and `ObjectTree::in_frame`.

## Nodes

The nodes icon in the toolbar opens a view below the model with everything in the file: the build, objects, colors,
textures, displacements, slices, toolpaths, and the images they use. Each is one node, however often it is used. A link
goes from what is used on the left to its user on the right, and says how often it is used, such as `× 3`. **Help** opens
a panel next to the nodes with what you can do there.

- **Click** a node to see more about it, and to select its objects in the 3D view. Colors and images select the objects
  that use them. Selecting an object in the 3D view or the tree highlights its node as well.
- **Double-click** an object to look at it as it is stored.
- **Drag** to move and use the wheel to zoom. The round button of a node hides what only it uses.
- **Find** highlights the nodes with a text in their name, kind, id, model file or details. `Enter` goes to the next one.

The fields next to the nodes change the chosen one, and the 3D view follows after each change:

- **Objects**: name, part number, type, and the position and rotation in each place that uses them or that they use. Also
  the operation of boolean shapes, and which color of a group is the default one.
- **Build**: position, rotation and part number of every item.
- **Colors**: each color, and the names of materials.
- **Displacement groups**: how high the image raises the surface, and an offset for all of it.
- **Displacements**: the color channel, tiling and filter of the image.
- **Images** of displacements and textures: **Replace** uses a PNG or JPEG file instead, which is
  stored in the 3MF file. The old image is removed if nothing else uses it.

Rotations are angles in degrees around the X, Y and Z axis of the build or the object that contains it, one after the
other. They turn an object around its own origin, so its position stays. Scale and mirroring are kept as well.

Links can be changed as well:

- **Add**: drag the round handle on the right of a node to what should use it, or click both. An object can go to the
  build, an assembly or a boolean shape, colors to a mesh, slices to any object, a texture to a texture group, and a displacement to a displacement group.
- **Replace**: drag a link to another node to use that instead. This changes all places that the link stands for, which
  keep their position.
- **Remove**: click a link and press `Del`. The "✕" next to a place in the fields removes only that one.
- **Copy**: click a link to the build or an assembly, and change its count. New copies are turned like the last one, and
  placed next to everything that is there.
- **New** adds a material or color, or an assembly or boolean shape that starts with the chosen object. A new boolean shape
  has it as both its base and operand, and the first other object that is linked to it takes one of these places. **Delete** removes the
  chosen node and all links to it.

**Import** adds objects of another 3MF file, together with everything that they use, such as components, colors, images
and slices. They become nodes of the main model file, and can also be added to the build right away. Then they are where
they are in the other build, but next to everything that is there. Sizes are converted if the unit is another one.
Toolpaths, thumbnails of objects and metadata of vendors are not imported.

In the 3D view and the tree, `Del` removes the selected items from the build, and `Ctrl+D` copies them next to everything
else. The same buttons are below the details of the selection. The object itself stays in the file.

What 3MF does not allow is refused with a reason, such as an object that would contain itself. Only the main model file
can use objects of other ones. Links from meshes to displacement groups cannot be changed yet.

`Ctrl+Z` and `Ctrl+Y` undo and redo changes. The arrows next to "Undo" and "Redo" list them all, with the latest first.
Choosing one also undoes or redoes those above it.

In JavaScript, use `fields(part, id, first, count)` of the `Loader`, and change the file with `set`, `connect`,
`reconnect`, `disconnect`, `setCount`, `copyItems`, `removeItems`, `combineItems`, `listImport`, `importObjects`, `removePlace`, `create`, `replaceImage`, `deleteNode` and `undo`. Then prepare the content again, and show it
with `update` of the `Viewer`, which keeps the camera and the section. In Rust, use `FieldPage::new`, `apply_change`, `import_objects` and
`Camera::keep_view`.

What is used but missing is red, and so are links that lead in a circle. In JavaScript, use `graph()` of the `Loader`, which returns `{ nodes, links }`. In Rust, use `Graph::new`.

## Resources

**Resources**, below the objects on the left, lists files to take something from. Add 3MF, STL and OBJ files and PNG or JPEG images with
**+ Add**, or drop them on the panel, also several together. Nothing uses them until you do one of these:

- **Look at it first**: click an object to see it on its own in the 3D view. The file does not change, and **Back** shows
  again what was there before.
- **Add it to the build**: click **+**, double-click the object or drag it into the 3D view. It is placed next to everything
  else.
- **Only link it**: drag an object into the Nodes view, where it becomes a node that nothing uses yet.
- **Use an image**: drag it into the Nodes view. On a texture or displacement, it replaces the image there, and otherwise
  it becomes a new texture, as with **+**. A texture is only visible once a texture group uses it, which has the position
  of each corner in the image. The viewer cannot create those.

An object that is "used" is in the file already. Adding it again makes another item of the same object, with the changes that
were made to it. **Import** adds its file to the list as well.

Pointing at **used** tells what uses an object, image or file, and a click selects it in the 3D view. An image counts as used
wherever the same image is, also if it came with an object.

**⋯** replaces or renames a resource, downloads the unchanged file, or removes it. What was taken from it stays. All of this
can be undone.

### STL and OBJ files

These do not tell the unit of their sizes, so the page asks for it. **⋯** can change it later. Corners at the same position
become one, and triangles without an area are left out.

Choose an OBJ file together with its `.mtl` file and the images of that. Each `o` becomes an object, and if there are several,
there is also an assembly with all of them in their places. Materials keep their name, color (`Kd`), opacity (`d` or `Tr`)
and image (`map_Kd`, as PNG or JPEG). Groups, colors of corners, lines and everything else are not used. The page tells
which files are missing.

### Newer versions of a file

**Replace** takes another version of a file. What was taken from it changes wherever it is used, and keeps its place. Objects
are found by their name, or by their id if they have none. An assembly that is named after its OBJ file is found under the new
file name as well. A file with a single object always replaces a single one. Objects
that are the same in both files stay as they are, with all changes that were made to them. Others keep a name, part number or
type that was changed, and a color that was given to an object without any.

The page lists what does not match, and asks first:

- Used objects that are missing in the new file. They stay as they are.
- Objects that do not fit where they are used, such as an assembly that cuts a boolean shape. They stay as well.
- Other changes that were made to an object, which its new version does not have.
- Objects that are more than twice as large or small as before, which can mean another unit. Changing the unit does not ask this.
- Images with other proportions. Only projects keep the list, so saving as 3MF asks once whether to save a project instead.

In JavaScript, use `resources`, `addResource`, `companionsOf`, `checkReplacement`, `replaceResource`, `renameResource`, `removeResource`, `resourceFile`, `resourceObjects`,
`useResource`, `useImage` and `resource` of the `Loader`. In Rust, use `Project` and `Content::from_import`.

## Save as 3MF

The disk icon, or `Ctrl+S`, saves the file with all changes. For projects, this is **Export 3MF** in the menu next to it. A window asks for the name and the folder. Firefox and Safari
do not offer that window to pages, so the page only asks for the name there, and the file is saved like a download. Content of unknown extensions and other files in the archive, such as the settings of slicers, are kept.
Objects are put after those that they use, because 3MF requires this order.

If something cannot be kept, the page lists it and asks first. That can be:

- Unknown values that name no extension.
- Digits of positions and rotations after the sixth decimal, see
  [issue 92](https://github.com/vshashi01/threemf2/issues/92).
- The type of files that `[Content_Types].xml` only gives for a single file, see
  [issue 58](https://github.com/vshashi01/threemf2/issues/58).

A file cannot be saved if several of its model files point to the same image or other part. In JavaScript, use `save()` and
`losses()` of the `Loader`, and in Rust `save_package` and `list_losses`.

## New project

The icon with the page and the plus starts a [project](#project-files) without objects and with an empty build. Fill it with
**Import**, which adds objects of as many 3MF files as you like, one after the other. In JavaScript, `emptyFile(unit)` returns
such a file for the `Loader`, and in Rust, use `empty_package`.

## Clear

The icon with the crossed out page closes the file, and asks first if there are unsaved changes. The page then looks as it
did before the first file: the camera, section, selection and tools are reset. Settings such as the theme, the grid and
the platform stay. In JavaScript, use `reset()` of the `Viewer`.

## See inside

- **Section** cuts everything open with a plane, across an axis, the current view or any direction. Cut solids have flat faces,
  in the color of the object if all of it has the same one. Only the section of open meshes can have gaps.
  Turn off "Filled" to leave the cut open and look at the inside, which is red like the back faces of meshes.
  For **Any direction**, enter a vector, which points to the side that is cut off. Or click the model to cut parallel
  to a face or across an edge, right through that point. Faces on the very outside cut through the middle instead, as
  nothing would be cut off there. "Pick" starts again.
- **See-through** makes the selection transparent, or everything if nothing is selected. Clicks go through to what
  is solid behind it.

Colors of the model that are not opaque are see-through too, unlike in thumbnails. Every solid only shows its
outside then. Where see-through surfaces of different colors are behind each other, the mixed color is approximate.

In JavaScript, use `setSection(x, y, z, position)`, `sectionPositionAt(x, y, z, point)`, `setSectionFilled(enable)`, `clearSection()` and
`setSeeThrough(nodes)`. In Rust, use `Settings::section`, `Settings::transparency` and `Selection::see_through`.

## Project files

**New project** starts one, and the arrow next to the disk icon saves an opened 3MF file as one. While a project is open,
the disk icon and `Ctrl+S` save the project, and **Export 3MF** in the same menu writes the finished file. Chrome and Edge
save a project again in the same place, and other browsers as another download. A project keeps

- the build and everything else that is worked on,
- the resources, and which of their objects are used,
- the unit to work in and the build platform. While it is open, changing them only changes the project.

The history, the camera and what is hidden are not kept. In JavaScript, use `saveProject(settings)` and `settings()` of the
`Loader`, and in Rust `Project`. A project file ends in `.threemf2proj` and is a ZIP archive with

- `project.json`: the version of the format, the settings with the sizes of the platform in millimeters, and the list of resources
  with the objects that were taken from them
- `content.3mf`: the build and everything else that is worked on, as a normal 3MF file
- `resources/`: the files to take something from, unchanged. The same file is only kept once

Version 2 of the format added which objects were taken from a resource, the unit of STL and OBJ files, and the other files
that an OBJ file uses. Projects without that are still version 1, which older
versions of the viewer can open.

A project of a newer version, or with something unknown in `project.json`, is refused, because it would lose that when it is
saved again. As in other 3MF files that are saved, positions and rotations are rounded to 6 decimals.

## Save as image

The camera in the toolbar saves the view as a PNG image, as large as on the screen, or 2 or 4 times that in both
directions, up to 8192 pixels. It has the background of the page and everything that is drawn into the view, such as
the outline of the selection, the axes, the grid and a finished ruler. The view cube, the scale and the panels are left out.

## Use it in a page

`examples/serve.rs` builds the module into `web/pkg`. [`web/main.js`](web/main.js) and the modules in
`web/page` are a complete example.

```js
import init, { Loader, Viewer } from "./pkg/threemf2_viewer.js";

await init();
const viewer = await Viewer.create(canvas);
const loader = new Loader(new Uint8Array(await file.arrayBuffer()));
const content = loader.build();
await viewer.show(content.description, content.words);
viewer.orbit(20, 0);
viewer.render();
```

`setSmoothing(3)` makes edges smooth, which takes 9 passes over the model. `render` does them all at once. To
stay responsive, call `renderPass(0)`, `renderPass(1)` and so on in separate frames until it returns `false`, and
start again with 0 when something changes. `finished()` tells when the GPU is done; call
`checkFinished()` every few milliseconds while waiting for it, as Firefox otherwise only checks every 100 ms. In Rust, these are `Settings::smoothing` and `Renderer::render_pass`.

Reading and preparing large files takes seconds, in which the page does not react. [`web/loader.js`](web/loader.js)
does it in a web worker instead, and can be stopped at any time. The viewer keeps what it shows until `show` is called.
Wait for `show` before calling anything else.

If the graphics memory is not enough for an image, the browser shows an empty one. After `finished()`, `checkMemory()`
tells whether that happened; draw with a smaller canvas then. `lostReason()` tells whether the browser stopped the GPU,
which needs a new viewer.

## Fast reader

**Fast reader (experimental)** in the settings reads files with the `experimental-fast-read` feature of `threemf2`, which is
faster for large meshes, slices and toolpaths. It is off by default: use it only for files you trust, and see the
[caveats](../README.md#caveats-of-experimental-fast-read). It applies to the next file that is opened, and to what is
imported into it. Preparing the 3D view takes as long with both.

The reader is chosen when the module is built, so there are two builds: `web/pkg`, and `web/pkg-fast` with the
`experimental-fast-read` feature of this crate. The page itself always uses the first one. The worker that reads the file
loads the one for the chosen reader, so the second one is only downloaded once it is used.

## Implicit surfaces

A surface is WGSL code with a function that is negative inside the solid, and a box to search:

```js
const ball = "fn surface_value(p: vec3f) -> f32 { return length(p) - 20.0; }";
await viewer.loadSurface(ball, [-20, -20, -20], [20, 20, 20], 1);
```

The last argument is the most that the value changes per unit of distance. With it, the steps are as long as the
value allows and no detail is missed. Without it they have a fixed length, and thin parts can be skipped.

In Rust, `ShaderSurface` also takes a transform, colors and gradients. The surfaces of `threemf2-thumbnail` that are
Rust functions cannot run on the GPU, and `SceneData::new` returns an error for them.

## Tests

`cargo test -p threemf2-viewer` compares images with those of `threemf2-thumbnail`. Without a GPU, these tests are
skipped. To look at the images, set `VIEWER_TEST_IMAGES` to a folder. `examples/compare.rs` does the same for files.

The page has tests of its own in `page-tests`, which use it like a person would:

```
cargo run --release -p threemf2-viewer --example test_page
```

This builds the page and runs the tests in Chrome or Edge, without opening a window. The path of another browser based on
Chromium can be set with `BROWSER`. After `--`, these options are possible:

- `--no-build` uses the last build, for changes that are only in `web`.
- `--software` draws without the graphics card, as the workflow for pull requests does.
- Part of a name only runs the tests that have it in theirs.

## Structure

- **Page:** each module in `web/page` has one topic, and only imports those below it. What several of them need is changed
  in one place: the image in `view.js`, the open file in `file.js`, and the selection in `selection.js`. They tell others
  about it with the events of `events.js`. The parts directly in `web` know nothing about the page.
- **Bindings:** `src/web/viewer.rs` draws and runs on the page. `src/web/loader.rs` reads and changes files in a worker.
- **Changes of a file:** `places.rs` names what is in a package, and `editor.rs` changes it step by step and remembers how to
  undo that. `edit.rs`, `copies.rs` and `layer_rules.rs` build on them, and `change.rs` on all of these. `import.rs` and
  `replace.rs` bring in other files.
- **What to draw:** `settings.rs` and `section.rs` say how a scene looks, `camera.rs` where it is seen from, and `bounds.rs`
  how large it is. They do not use the GPU themselves.
- **Preparing:** the modules in `scene_data` turn a scene into the numbers that the shaders read, each for one kind of
  shape. `layers.rs` does that for slices and toolpaths.
- **Drawing:** the modules in `renderer` are the only ones that use the GPU, next to `src/web/viewer.rs`. `mod.rs` puts an
  image together, `pipelines.rs` compiles the shaders, `target.rs` holds the images, `draw.rs` draws the shapes, and
  `pick.rs` finds out what is at a pixel.
