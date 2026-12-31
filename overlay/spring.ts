export interface State { position: number; velocity: number }

// Closed form of a damped spring. Time is in seconds, velocity in units/second.
export function spring(start: State, target: number, time: number, speed = 1): State {
  const damping = 16 * speed, frequency = 15 * speed;
  const a = start.position - target;
  const b = (start.velocity + damping * a) / frequency;
  const decay = Math.exp(-damping * time);
  const cos = Math.cos(frequency * time), sin = Math.sin(frequency * time);
  const offset = decay * (a * cos + b * sin);
  return {
    position: target + offset,
    velocity: frequency * decay * (b * cos - a * sin) - damping * offset,
  };
}

// Generate a finite WAAPI effect, sampling the same trajectory on interruption.
export function springEffect(node: HTMLElement, frame: (progress: number) => Keyframe) {
  let start: State = {position: 0, velocity: 0};
  let animation: Animation | undefined;
  let goal = 0;
  let speed = 1;
  function reset(value = 0) {
    animation?.cancel();
    animation = undefined;
    start = {position: value, velocity: 0};
    goal = value;
  }
  function move(target: number, duration: number) {
    const elapsed = Number(animation?.currentTime ?? 0) / 1000;
    start = animation && animation.playState !== "finished"
      ? spring(start, goal, elapsed, speed)
      : {position: goal, velocity: 0};
    animation?.cancel();
    goal = target;
    speed = 400 / duration;
    const steps = Math.ceil(duration / 12);
    const frames = Array.from({length: steps + 1}, (_, i) =>
      frame(i === steps ? goal : spring(start, goal, duration * i / steps / 1000, speed).position));
    animation = node.animate(frames, {duration, fill: target === 0 ? "forwards" : "none"});
  }
  return {reset, move};
}
