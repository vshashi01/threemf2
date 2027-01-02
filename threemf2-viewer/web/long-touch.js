// Opens menus with a long touch. Browsers report it at different times, and Safari does not at all.

const HOLD_TIME = 500;
/// How far fingers may move without meaning it, in pixels.
export const TOUCH_SLOP = 10;

/// Calls `open` with the place in the window, and the element there, once a finger or pen rests on the element or what is in
/// it. Releasing it is not a click then.
export function onLongTouch(element, open) {
  let touch;
  let isHeld = false;
  let isOpened = false;
  let openTime = -Infinity;

  const stop = () => {
    clearTimeout(touch?.timer);
    touch = undefined;
  };
  const finish = () => {
    const { x, y, target } = touch;
    stop();
    isOpened = true;
    openTime = performance.now();
    open(x, y, target);
  };

  element.addEventListener("pointerdown", (event) => {
    stop();
    isOpened = false;
    isHeld = event.pointerType !== "mouse" && event.button === 0;
    // A second finger moves the view
    if (!isHeld || !event.isPrimary) return;
    const { clientX: x, clientY: y, target } = event;
    touch = { x, y, target, timer: setTimeout(finish, HOLD_TIME) };
  }, { capture: true });
  element.addEventListener("pointermove", ({ clientX, clientY }) => {
    if (touch && Math.hypot(clientX - touch.x, clientY - touch.y) >= TOUCH_SLOP) stop();
  }, { capture: true });
  for (const type of ["pointerup", "pointercancel"]) {
    element.addEventListener(type, () => {
      stop();
      isHeld = false;
    }, { capture: true });
  }
  element.addEventListener("click", (event) => {
    if (!isOpened) return;
    isOpened = false;
    event.preventDefault();
    event.stopPropagation();
  }, { capture: true });
  // Some browsers send this while the finger rests, and others when it is released
  element.addEventListener("contextmenu", (event) => {
    if (!isHeld && performance.now() - openTime > 2 * HOLD_TIME) return;
    event.preventDefault();
    event.stopPropagation();
    if (touch) finish();
  }, { capture: true });
}
