CREATE TABLE meals(day text,meal text,PRIMARY KEY(day,meal));
CREATE TABLE ingredients(day text,meal text,ingredient text,unit text,amount int NOT NULL CHECK(amount>0),PRIMARY KEY(day,meal,ingredient,unit),FOREIGN KEY(day,meal) REFERENCES meals);
