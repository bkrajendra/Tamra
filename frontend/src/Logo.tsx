/** Tamra's logo, which is also the browser tab's icon. */
export function Logo({ size = 40 }: { size?: number }) {
  return <img className="logo" src="/icon.svg" width={size} height={size} alt="" />;
}
