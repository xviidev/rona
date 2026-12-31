import { baseIconProps, type IconProps } from "./types";

export function AlignTopEdgeIcon({
  size = 16,
  strokeWidth = 1.8,
  filled = false,
  className,
  ...props
}: IconProps) {
  return (
    <svg {...baseIconProps(size, strokeWidth, filled)} className={className} {...props}>
      <path d="M5 9L5 19C5 20.1046 5.89543 21 7 21H8C9.10457 21 10 20.1046 10 19L10 9C10 7.89543 9.10457 7 8 7H7C5.89543 7 5 7.89543 5 9Z" />
      <path d="M14 9L14 13C14 14.1046 14.8954 15 16 15H17C18.1046 15 19 14.1046 19 13V9C19 7.89543 18.1046 7 17 7H16C14.8954 7 14 7.89543 14 9Z" />
      <path d="M3 3H21" />
    </svg>
  );
}
