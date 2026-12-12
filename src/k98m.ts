import type { PairedDevice } from "./api";

export const K98M = 0xb38e;
export const functionKeys = [0x1a7, 0x103, 0x108, 0x10a, 0x11c, 0xe5, 0xe7, 0xe8, 0xe9];
export const actionKeys = [0x1a3, 0x1a4, 0x1a5];
export const keyboardKeys = [...functionKeys, ...actionKeys];

export function isK98M(device: PairedDevice) {
  return device.kind === "Keyboard" && device.wpid === K98M;
}

export function customizable(device: PairedDevice) {
  return device.kind === "Mouse" || isK98M(device);
}
