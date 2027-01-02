// What happens on the page. Modules only import those below them, and listen to these to follow what others do.

/// Creates an event. `emit` calls everything that was given to `on`, in this order and with the same values.
export function createEvent() {
  const listeners = [];
  return {
    on: (listener) => listeners.push(listener),
    emit: (...values) => listeners.forEach((listener) => listener(...values)),
  };
}
