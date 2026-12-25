/** The layers of a board, stacked. */
export function Logo({ size = 40 }: { size?: number }) {
  return (
    <svg
      className="logo"
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinejoin="round"
      strokeLinecap="round"
      aria-hidden="true"
    >
      <path d="M16 2.5 28.5 9 16 15.5 3.5 9Z" />
      <path d="M12.8 9 16 7.3 19.2 9" />
      <path d="M3.5 9v14L16 29.5 28.5 23V9" />
      <path d="M3.5 13.7 16 20.2l12.5-6.5M3.5 18.4 16 24.9l12.5-6.5" />
    </svg>
  );
}
