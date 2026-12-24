// One typed value was turned down. `field`: any name its form gives it.
export class Invalid extends Error {
    readonly field: string;

    constructor(field: string, message: string) {
        super(message);
        this.field = field;
    }
}
