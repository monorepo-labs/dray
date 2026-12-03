"use client";

import { useState, useTransition } from "react";

import { signOutDevice, signOutEverywhere } from "@/app/app/account/actions";

import { BOX, DANGER, ERROR, LABEL, MUTED, ROWS, SECONDARY } from "./styles";

export type Device = {
  id: string;
  name: string;
  app: string;
  signedIn: string;
  lastUsed: string;
  location: string;
};

const GRID = "sm:grid sm:grid-cols-[minmax(0,1fr)_72px_96px_96px_120px_104px] sm:items-center sm:gap-4";

/// Every app signed in to the account, each signed out on its own or all
/// together. Both ask once more on the same button, as unlinking does.
export function DeviceList({ devices }: { devices: Device[] }) {
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [pending, start] = useTransition();

  const everywhere = () =>
    start(async () => {
      setError(await signOutEverywhere());
      setConfirming(false);
    });

  return (
    <section className="mt-16 flex flex-col gap-4">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-[20px] leading-6 tracking-[-0.02em]">Devices</h2>
        <button
          type="button"
          disabled={pending}
          onClick={() => (confirming ? everywhere() : setConfirming(true))}
          onBlur={() => setConfirming(false)}
          className={DANGER}
        >
          {confirming ? "Really sign out everywhere?" : "Sign out everywhere"}
        </button>
      </div>
      {error && <p className={ERROR}>{error}</p>}
      {devices.length === 0 ? (
        <div className={`${BOX} px-4 py-8 text-center text-[14px] ${MUTED}`}>No apps signed in</div>
      ) : (
        <div className={ROWS}>
          <div className={`hidden px-4 py-3 ${GRID}`}>
            <span className={LABEL}>Device</span>
            <span className={LABEL}>App</span>
            <span className={LABEL}>Signed in</span>
            <span className={LABEL}>Last used</span>
            <span className={LABEL}>Location</span>
            <span />
          </div>
          {devices.map((d) => (
            <DeviceRow key={d.id} device={d} />
          ))}
        </div>
      )}
    </section>
  );
}

function DeviceRow({ device }: { device: Device }) {
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  return (
    <div className="px-4 py-3">
      <div className={`flex flex-col gap-1 ${GRID}`}>
        <p className="truncate text-[15px]" title={device.name}>
          {device.name}
        </p>
        <Cell label="App">{device.app}</Cell>
        <Cell label="Signed in">{device.signedIn}</Cell>
        <Cell label="Last used">{device.lastUsed}</Cell>
        <Cell label="Location">{device.location}</Cell>
        <button
          type="button"
          disabled={pending}
          onClick={() =>
            confirming ? start(async () => setError(await signOutDevice(device.id))) : setConfirming(true)
          }
          onBlur={() => setConfirming(false)}
          className={`${confirming ? DANGER : SECONDARY} mt-2 sm:mt-0`}
        >
          {confirming ? "Really?" : "Sign out"}
        </button>
      </div>
      {error && <p className={`mt-2 ${ERROR}`}>{error}</p>}
    </div>
  );
}

/// A value, named by its column's header on a wide screen and by its own
/// label once the row stacks.
function Cell({ label, children }: { label: string; children: string }) {
  return (
    <p className={`flex gap-2 text-[13px] ${MUTED}`}>
      <span className={`${LABEL} w-24 shrink-0 leading-5 sm:hidden`}>{label}</span>
      <span className="truncate" title={children}>
        {children}
      </span>
    </p>
  );
}
