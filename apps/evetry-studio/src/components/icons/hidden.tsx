import { baseIconProps, type IconProps } from "./types";

export function HiddenIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M3 3l18 18M10.6 10.6a2.8 2.8 0 0 0 3.9 3.9M9.9 5.3A9.7 9.7 0 0 1 12 5c6 0 9.5 7 9.5 7a17 17 0 0 1-3.1 4.2M6.2 6.8A16.5 16.5 0 0 0 2.5 12s3.5 7 9.5 7c1.4 0 2.7-.3 3.9-.8" />
    </svg>
  );
}
