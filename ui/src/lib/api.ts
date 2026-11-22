// SPDX-License-Identifier: GPL-3.0-or-later
// Typed wrappers around the Tauri commands in src-tauri/src/commands.rs.
import { invoke, isTauri } from '@tauri-apps/api/core';

export type KeyNotation = 'classic' | 'camelot' | 'open_key';

export interface AppInfo {
  version: string;
  os: string;
  arch: string;
}

export interface DeviceInfo {
  name: string;
  backend: string;
  kind: string;
  driver: string;
}

export const hasBackend = (): boolean => isTauri();

export const appInfo = () => invoke<AppInfo>('app_info');
export const computeDevices = () => invoke<DeviceInfo[]>('compute_devices');
export const formatKey = (key: number, notation: KeyNotation) =>
  invoke<string>('format_key', { key, notation });
