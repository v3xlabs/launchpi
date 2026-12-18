import { createSignal } from "solid-js";

import { readStorage, writeStorage } from "../../utils/storage";

const rackEarsKey = "launchpi-rack-ears";

const [areShown, setAreShown] = createSignal(readStorage(rackEarsKey) !== "off");

export const areRackEarsShown = areShown;

export const toggleRackEars = () => {
  const isNext = !areShown();

  setAreShown(isNext);
  writeStorage(rackEarsKey, isNext ? "on" : "off");
};
