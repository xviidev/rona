import type { IconComponent, IconProps } from "./types";

export interface DynamicIconProps extends IconProps {
  icon: IconComponent;
}

/** Lightweight renderer for dynamic standalone icon components (zero dependencies). */
export function Icon({ icon: Comp, ...props }: DynamicIconProps) {
  return <Comp {...props} />;
}
