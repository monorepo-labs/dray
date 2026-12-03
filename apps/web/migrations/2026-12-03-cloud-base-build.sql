-- Cloud base builds after the schema review (#1810). Hand SQL: db:migrate
-- can't rename a column or make a partial index. Run this before db:migrate,
-- which would otherwise add an empty "providerMachineId" beside the old one.

-- The provider's id for the build machine, named apart from cloud_machine ids.
alter table "cloud_base_build" rename column "machineId" to "providerMachineId";

-- The image each build saved, so an old base can be found and cleaned up.
alter table "cloud_base_build" add column if not exists "snapshot" text;

-- One build in flight per project, whatever presses Build at once.
create unique index if not exists "cloud_base_build_one_building_uidx"
  on "cloud_base_build" ("projectId") where status = 'building';
